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
        Self { bones: rests, parts }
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

    fn solve(&self, transforms: &[CFrame], live: bool) -> Vec<CFrame> {
        let mut world: Vec<CFrame> = Vec::with_capacity(self.bones.len());
        for (index, rest) in self.bones.iter().enumerate() {
            let frame = match &rest.anchor {
                Anchor::Bone(parent) => world.get(*parent).copied().unwrap_or(CFrame::IDENTITY),
                Anchor::Part(part) => {
                    let part = &self.parts[*part];
                    world.get(part.bone).map(|bone| *bone * part.offset).unwrap_or_else(|| part.part.cframe())
                }
                Anchor::Static(part) => part.cframe(),
            };
            let cframe = if live { rest.bone.read(|state| state.cframe) } else { rest.cframe };
            world.push(frame * cframe * transforms.get(index).copied().unwrap_or(CFrame::IDENTITY));
        }
        world
    }

    fn apply(&self, transforms: &[CFrame], live: bool) {
        let world = self.solve(transforms, live);
        for (index, rest) in self.bones.iter().enumerate() {
            let transform = transforms.get(index).copied().unwrap_or(CFrame::IDENTITY);
            if rest.bone.read(|state| state.transform) != transform {
                rest.bone.update(|state| state.transform = transform);
            }
        }
        for part in &self.parts {
            let target = world[part.bone] * part.offset;
            if part.part.cframe() != target {
                part.part.set_cframe(target);
            }
        }
    }

    pub fn pose(&self, transforms: &[CFrame]) {
        self.apply(transforms, true);
    }

    pub fn pose_captured(&self, transforms: &[CFrame]) {
        self.apply(transforms, false);
    }

    pub fn restore(&self) {
        self.apply(&vec![CFrame::IDENTITY; self.bones.len()], false);
    }
}
