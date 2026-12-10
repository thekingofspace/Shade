use crate::datatypes::CFrame;
use crate::instance::{BasePart, Bone, ClassHandle, Instance, Model};

#[derive(Clone, Debug)]
pub enum Anchor {
    Bone(usize),
    Part(usize),
    Static(BasePart),
}

#[derive(Clone, Debug)]
pub struct BoneRest {
    pub bone: Bone,
    pub name: String,
    pub anchor: Anchor,
    pub cframe: CFrame,
}

#[derive(Clone, Debug)]
pub struct PartRest {
    pub part: BasePart,
    pub bone: usize,
    pub offset: CFrame,
}

#[derive(Clone, Debug, Default)]
pub struct Rig {
    pub bones: Vec<BoneRest>,
    pub parts: Vec<PartRest>,
    settled: SettledPose,
}

const UNSETTLED: u64 = u64::MAX;

#[derive(Default)]
struct Settled {
    transforms: Vec<CFrame>,
    revisions: Vec<u64>,
}

#[derive(Default)]
struct SettledPose(parking_lot::Mutex<Option<Settled>>);

impl Clone for SettledPose {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl std::fmt::Debug for SettledPose {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SettledPose")
    }
}

struct Recorder {
    revisions: Vec<u64>,
    valid: bool,
}

impl Recorder {
    fn read(&mut self, instance: &Instance) -> u64 {
        let revision = instance.revision();
        self.revisions.push(revision);
        revision
    }

    fn wrote(&mut self, slot: usize, before: u64, instance: &Instance) {
        let after = instance.revision();
        self.revisions[slot] = if after == before.wrapping_add(1) { after } else { UNSETTLED };
    }
}

pub fn nearest_bone(instance: &Instance, stop: &Instance) -> Option<Bone> {
    instance.ancestors().take_while(|ancestor| ancestor != stop).find_map(|ancestor| Bone::cast(&ancestor))
}

pub fn bone_world(bone: &Bone) -> CFrame {
    let (cframe, transform) = bone.read(|state| (state.cframe, state.transform));
    parent_frame(bone.instance()) * cframe * transform
}

pub fn bone_parent_frame(bone: &Bone) -> CFrame {
    parent_frame(bone.instance())
}

fn parent_frame(instance: &Instance) -> CFrame {
    match instance.parent() {
        Some(parent) => match (Bone::cast(&parent), BasePart::cast(&parent)) {
            (Some(bone), _) => bone_world(&bone),
            (None, Some(part)) => part.cframe(),
            (None, None) => CFrame::IDENTITY,
        },
        None => CFrame::IDENTITY,
    }
}

impl Rig {
    pub fn capture(model: &Model, root: &BasePart) -> Self {
        let stop = model.instance().clone();
        let descendants = stop.descendants();
        let bones: Vec<Bone> = descendants.iter().filter_map(Bone::cast).collect();
        let index_of = |bone: &Bone| bones.iter().position(|candidate| candidate.instance() == bone.instance());
        let mut parts: Vec<PartRest> = Vec::new();
        for instance in &descendants {
            let Some(part) = BasePart::cast(instance) else {
                continue;
            };
            if part.instance() == root.instance() {
                continue;
            }
            if let Some(bone) = nearest_bone(instance, &stop).and_then(|bone| index_of(&bone)) {
                parts.push(PartRest { part, bone, offset: CFrame::IDENTITY });
            }
        }
        let mut rests: Vec<BoneRest> = Vec::with_capacity(bones.len());
        let mut world: Vec<CFrame> = Vec::with_capacity(bones.len());
        for bone in &bones {
            let parent = bone.parent();
            let anchor = match parent.as_ref() {
                Some(parent) if Bone::cast(parent).is_some() => Bone::cast(parent).and_then(|parent| index_of(&parent)).map(Anchor::Bone),
                Some(parent) => BasePart::cast(parent).map(|part| match parts.iter().position(|rest| rest.part.instance() == part.instance()) {
                    Some(index) => Anchor::Part(index),
                    None => Anchor::Static(part),
                }),
                None => None,
            }
            .unwrap_or_else(|| Anchor::Static(root.clone()));
            let frame = match &anchor {
                Anchor::Bone(index) => world.get(*index).copied().unwrap_or(CFrame::IDENTITY),
                Anchor::Part(index) => parts[*index].part.cframe(),
                Anchor::Static(part) => part.cframe(),
            };
            let cframe = bone.read(|state| state.cframe);
            world.push(frame * cframe);
            rests.push(BoneRest { bone: bone.clone(), name: bone.name(), anchor, cframe });
        }
        for part in &mut parts {
            part.offset = world[part.bone].inverse() * part.part.cframe();
        }
        Self { bones: rests, parts, settled: SettledPose::default() }
    }

    pub fn is_empty(&self) -> bool {
        self.bones.is_empty()
    }

    pub fn index(&self, name: &str) -> Option<usize> {
        self.bones.iter().position(|rest| rest.name == name)
    }

    pub fn bone_index(&self, bone: &Bone) -> Option<usize> {
        self.bones.iter().position(|rest| rest.bone.instance() == bone.instance())
    }

    pub fn bone_of_part(&self, part: &BasePart) -> Option<usize> {
        self.parts.iter().find(|rest| rest.part.instance() == part.instance()).map(|rest| rest.bone)
    }

    pub fn contains_part(&self, part: &BasePart) -> bool {
        self.bone_of_part(part).is_some()
    }

    pub fn current_transforms(&self) -> Vec<CFrame> {
        self.bones.iter().map(|rest| rest.bone.read(|state| state.transform)).collect()
    }

    pub fn offsets_changed(&self) -> bool {
        self.bones.iter().any(|rest| rest.bone.read(|state| state.cframe) != rest.cframe)
    }

    fn solve(&self, transforms: &[CFrame], live: bool, mut recorder: Option<&mut Recorder>, bone_slots: &mut Vec<usize>) -> Vec<CFrame> {
        let mut world: Vec<CFrame> = Vec::with_capacity(self.bones.len());
        for (index, rest) in self.bones.iter().enumerate() {
            let frame = match &rest.anchor {
                Anchor::Bone(parent) => world.get(*parent).copied().unwrap_or(CFrame::IDENTITY),
                Anchor::Part(part) => {
                    let part = &self.parts[*part];
                    match world.get(part.bone) {
                        Some(bone) => *bone * part.offset,
                        None => {
                            if let Some(recorder) = recorder.as_deref_mut() {
                                recorder.valid = false;
                            }
                            part.part.cframe()
                        }
                    }
                }
                Anchor::Static(part) => {
                    if let Some(recorder) = recorder.as_deref_mut() {
                        recorder.read(part.instance());
                    }
                    part.cframe()
                }
            };
            if let Some(recorder) = recorder.as_deref_mut() {
                bone_slots.push(recorder.revisions.len());
                recorder.read(rest.bone.instance());
            }
            let cframe = if live { rest.bone.read(|state| state.cframe) } else { rest.cframe };
            world.push(frame * cframe * transforms.get(index).copied().unwrap_or(CFrame::IDENTITY));
        }
        world
    }

    fn apply(&self, transforms: &[CFrame], live: bool, mut recorder: Option<&mut Recorder>) {
        let mut bone_slots = Vec::new();
        let world = self.solve(transforms, live, recorder.as_deref_mut(), &mut bone_slots);
        for (index, rest) in self.bones.iter().enumerate() {
            let transform = transforms.get(index).copied().unwrap_or(CFrame::IDENTITY);
            if rest.bone.read(|state| state.transform) != transform {
                rest.bone.update(|state| state.transform = transform);
                if let Some(recorder) = recorder.as_deref_mut() {
                    let slot = bone_slots[index];
                    let before = recorder.revisions[slot];
                    recorder.wrote(slot, before, rest.bone.instance());
                }
            }
        }
        for part in &self.parts {
            let target = world[part.bone] * part.offset;
            let read = recorder.as_deref_mut().map(|recorder| (recorder.revisions.len(), recorder.read(part.part.instance())));
            if part.part.cframe() != target {
                part.part.set_cframe(target);
                if let (Some(recorder), Some((slot, before))) = (recorder.as_deref_mut(), read) {
                    recorder.wrote(slot, before, part.part.instance());
                }
            }
        }
    }

    fn unchanged(&self, settled: &Settled) -> bool {
        let mut stored = settled.revisions.iter();
        for rest in &self.bones {
            if let Anchor::Static(part) = &rest.anchor
                && stored.next() != Some(&part.instance().revision())
            {
                return false;
            }
            if stored.next() != Some(&rest.bone.instance().revision()) {
                return false;
            }
        }
        for part in &self.parts {
            if stored.next() != Some(&part.part.instance().revision()) {
                return false;
            }
        }
        stored.next().is_none()
    }

    pub fn pose(&self, transforms: &[CFrame]) {
        self.apply(transforms, true, None);
    }

    pub fn pose_animated(&self, transforms: &[CFrame]) {
        if let Some(settled) = self.settled.0.lock().as_ref()
            && settled.transforms == transforms
            && self.unchanged(settled)
        {
            return;
        }
        let mut recorder = Recorder { revisions: Vec::with_capacity(self.bones.len() * 2 + self.parts.len()), valid: true };
        self.apply(transforms, true, Some(&mut recorder));
        let settled = recorder.valid.then(|| Settled { transforms: transforms.to_vec(), revisions: recorder.revisions });
        *self.settled.0.lock() = settled;
    }

    pub fn pose_captured(&self, transforms: &[CFrame]) {
        self.apply(transforms, false, None);
    }

    pub fn restore(&self) {
        self.apply(&vec![CFrame::IDENTITY; self.bones.len()], false, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::datatypes::Vector3;
    use crate::instance::Part;

    #[test]
    fn settled_poses_skip_writes_until_an_input_changes() {
        let model = Model::new();
        let root = Part::new();
        root.update(|state| {
            state.anchored = true;
            state.cframe = CFrame::new(Vector3::new(0.0, 3.0, 0.0));
        });
        root.attach_unchecked(model.instance());
        let shoulder = Bone::new();
        shoulder.update(|state| state.cframe = CFrame::new(Vector3::new(1.0, 0.0, 0.0)));
        shoulder.attach_unchecked(root.instance());
        let arm = Part::new();
        arm.update(|state| state.cframe = CFrame::new(Vector3::new(1.0, 1.0, 0.0)));
        arm.attach_unchecked(shoulder.instance());
        let rig = Rig::capture(&model, &root);
        let rest = arm.cframe();
        let raised = CFrame::from_quaternion(Vector3::ZERO, bevy::math::Quat::from_rotation_z(1.0));

        rig.pose_animated(&[CFrame::IDENTITY]);
        let revisions = (arm.instance().revision(), shoulder.instance().revision());
        rig.pose_animated(&[CFrame::IDENTITY]);
        assert_eq!((arm.instance().revision(), shoulder.instance().revision()), revisions, "an unchanged pose writes nothing");

        arm.set_cframe(CFrame::new(Vector3::new(9.0, 9.0, 9.0)));
        rig.pose_animated(&[CFrame::IDENTITY]);
        assert_eq!(arm.cframe(), rest, "a moved part snaps back to its pose");

        shoulder.update(|state| state.transform = raised);
        rig.pose_animated(&[CFrame::IDENTITY]);
        assert_eq!(shoulder.read(|state| state.transform), CFrame::IDENTITY, "a written Transform is reset");

        rig.pose_animated(&[raised]);
        let posed = arm.cframe();
        assert!(posed.position.distance(rest.position) > 0.1);
        let revision = arm.instance().revision();
        rig.pose_animated(&[raised]);
        assert_eq!(arm.instance().revision(), revision);

        shoulder.update(|state| state.cframe = CFrame::new(Vector3::new(2.0, 0.0, 0.0)));
        rig.pose_animated(&[raised]);
        assert!((arm.cframe().position.x - posed.position.x - 1.0).abs() < 1e-4, "a changed bone offset moves its parts");

        root.set_cframe(CFrame::new(Vector3::new(0.0, 13.0, 0.0)));
        rig.pose_animated(&[raised]);
        assert!((arm.cframe().position.y - posed.position.y - 10.0).abs() < 1e-4, "parts follow the root");
    }
}
