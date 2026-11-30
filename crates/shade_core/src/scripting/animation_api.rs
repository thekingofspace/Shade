use std::sync::Arc;

use mlua::{AnyUserData, Error, Function, Lua, MetaMethod, Thread, UserData, UserDataFields, UserDataMethods};

use super::runtime_handle;
use super::scheduler::ResumeArgs;
use super::signal_api::LuaSignal;
use crate::animation::{AnimationData, AnimatorState, TrackShared, capture_rest, load_blocking, rig_of};
use crate::instance::{DataModel, Instance};
use crate::tasks::spawn_blocking;

#[derive(Clone)]
pub struct LuaAnimationTrack(pub Arc<TrackShared>);

impl UserData for LuaAnimationTrack {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "AnimationTrack");
        fields.add_field_method_get("Name", |_, this| Ok(this.0.name.clone()));
        fields.add_field_method_get("Length", |_, this| Ok(this.0.data.length));
        fields.add_field_method_get("IsPlaying", |_, this| Ok(this.0.state.lock().playing));
        fields.add_field_method_get("Speed", |_, this| Ok(this.0.state.lock().speed));
        fields.add_field_method_get("WeightCurrent", |_, this| Ok(this.0.state.lock().weight));
        fields.add_field_method_get("WeightTarget", |_, this| Ok(this.0.state.lock().target_weight));
        fields.add_field_method_get("Priority", |_, this| Ok(format!("{:?}", this.0.state.lock().priority)));
        fields.add_field_method_get("Looped", |_, this| Ok(this.0.state.lock().looped));
        fields.add_field_method_set("Looped", |_, this, looped: bool| {
            this.0.state.lock().looped = looped;
            Ok(())
        });
        fields.add_field_method_get("TimePosition", |_, this| Ok(this.0.state.lock().time));
        fields.add_field_method_set("TimePosition", |_, this, time: f32| {
            this.0.state.lock().time = time.clamp(0.0, this.0.data.length);
            Ok(())
        });
        fields.add_field_method_get("Stopped", |_, this| Ok(LuaSignal(this.0.stopped.clone())));
        fields.add_field_method_get("Ended", |_, this| Ok(LuaSignal(this.0.ended.clone())));
        fields.add_field_method_get("DidLoop", |_, this| Ok(LuaSignal(this.0.did_loop.clone())));
        fields.add_field_method_get("KeyframeReached", |_, this| Ok(LuaSignal(this.0.keyframe_reached.clone())));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Play", |_, this, (fade, weight, speed): (Option<f32>, Option<f32>, Option<f32>)| {
            this.0.play(fade.unwrap_or(0.1), weight.unwrap_or(1.0), speed.unwrap_or(1.0));
            Ok(())
        });
        methods.add_method("Stop", |_, this, fade: Option<f32>| {
            this.0.stop(fade.unwrap_or(0.1));
            Ok(())
        });
        methods.add_method("AdjustSpeed", |_, this, speed: Option<f32>| {
            this.0.state.lock().speed = speed.unwrap_or(1.0);
            Ok(())
        });
        methods.add_method("AdjustWeight", |_, this, (weight, fade): (Option<f32>, Option<f32>)| {
            let mut state = this.0.state.lock();
            state.target_weight = weight.unwrap_or(1.0).max(0.0);
            let fade = fade.unwrap_or(0.1);
            state.fade_rate = if fade <= 0.0 { f32::INFINITY } else { 1.0 / fade };
            Ok(())
        });
        methods.add_method("GetMarkerReachedSignal", |_, this, name: String| Ok(LuaSignal(this.0.marker(&name))));
        methods.add_method("GetTimeOfKeyframe", |_, this, name: String| {
            this.0
                .data
                .events
                .iter()
                .find(|event| event.name == name)
                .map(|event| event.time)
                .ok_or_else(|| Error::runtime(format!("{name} is not an event in {}", this.0.name)))
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(format!("AnimationTrack {}", this.0.name)));
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: AnyUserData| {
            Ok(other.borrow::<LuaAnimationTrack>().is_ok_and(|other| Arc::ptr_eq(&other.0, &this.0)))
        });
    }
}

fn project_root(lua: &Lua) -> mlua::Result<std::path::PathBuf> {
    let runtime = runtime_handle(lua)?;
    Ok(runtime
        .game
        .cast::<DataModel>()
        .and_then(|game| game.file_storage())
        .and_then(|storage| storage.vfs())
        .map(|vfs| vfs.root().to_path_buf())
        .unwrap_or_else(|| runtime.asset_folder().root().to_path_buf()))
}

fn attach(animator: &Instance, name: String, data: Arc<AnimationData>) -> mlua::Result<LuaAnimationTrack> {
    capture_rest(animator, &data).map_err(Error::runtime)?;
    let track = TrackShared::new(name, data);
    animator.update_state(|state: &mut AnimatorState| state.tracks.push(track.clone()));
    Ok(LuaAnimationTrack(track))
}

pub fn animator_methods(lua: &Lua, wrap_yielding: &Function) -> mlua::Result<Vec<(&'static str, Function)>> {
    let load = lua.create_function(|lua, (thread, this, animation): (Thread, Instance, Instance)| {
        rig_of(&this).map_err(Error::runtime)?;
        let id = animation
            .get_property("AnimationId")
            .ok()
            .and_then(|value| value.string_value().ok())
            .filter(|id| !id.is_empty())
            .ok_or_else(|| Error::runtime(format!("{} has no AnimationId", animation.full_name())))?;
        let root = project_root(lua)?;
        let name = animation.name();
        let remote = runtime_handle(lua)?.scheduler.remote();
        let animator = this.clone();
        let task = spawn_blocking(move || load_blocking(&root, &id));
        crate::tasks::spawn(async move {
            let args = match task.await {
                Ok(Ok(data)) => ResumeArgs::success(ResumeArgs::Callback(Box::new(move |lua| {
                    mlua::IntoLuaMulti::into_lua_multi(attach(&animator, name, data)?, lua)
                }))),
                Ok(Err(message)) => ResumeArgs::Failure(message),
                Err(error) => ResumeArgs::Failure(error.to_string()),
            };
            remote.resume(thread, args);
        });
        Ok((false, None::<LuaAnimationTrack>))
    })?;
    Ok(vec![
        ("LoadAnimation", wrap_yielding.call::<Function>(load)?),
        (
            "GetPlayingAnimationTracks",
            lua.create_function(|_, this: Instance| {
                Ok(this
                    .with_state(|state: &AnimatorState| {
                        state.tracks.iter().filter(|track| track.state.lock().playing).cloned().map(LuaAnimationTrack).collect::<Vec<_>>()
                    })
                    .unwrap_or_default())
            })?,
        ),
    ])
}

crate::luau_types!(crate::typedefs::TypeSection::Declarations, 70, r#"
declare extern type AnimationTrack with
	Name: string
	Length: number
	IsPlaying: boolean
	Speed: number
	WeightCurrent: number
	WeightTarget: number
	Priority: string
	Looped: boolean
	TimePosition: number
	Stopped: GameBindableInput<()>
	Ended: GameBindableInput<()>
	DidLoop: GameBindableInput<()>
	KeyframeReached: GameBindableInput<...any>
	function Play(self, fadeTime: number?, weight: number?, speed: number?): ()
	function Stop(self, fadeTime: number?): ()
	function AdjustSpeed(self, speed: number?): ()
	function AdjustWeight(self, weight: number?, fadeTime: number?): ()
	function GetMarkerReachedSignal(self, name: string): GameBindableInput<...any>
	function GetTimeOfKeyframe(self, name: string): number
end
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("Animator"), 0, r#"
function LoadAnimation(self, animation: Animation): AnimationTrack
function GetPlayingAnimationTracks(self): { AnimationTrack }
"#);
