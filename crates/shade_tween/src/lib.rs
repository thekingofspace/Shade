use std::sync::Arc;

use bevy::prelude::*;
use mlua::{Error, FromLua, Function, Lua, MetaMethod, Table, UserData, UserDataFields, UserDataMethods, Value};
use parking_lot::Mutex;
use shade_core::extension::ShadeExtension;
use shade_core::instance::classes::SERVICE_INSTANCE;
use shade_core::instance::{ClassDescriptor, ClassMeta, Instance, ServiceScope, Variant};
use shade_core::scripting::convert::lua_to_variant;
use shade_core::scripting::signal_api::LuaSignal;
use shade_core::signal::GameBindableInput;
use shade_core::enums::{EasingDirection, EasingStyle, ShadeEnum};
use shade_core::scripting::RuntimeHandle;
use shade_core::{ActiveGame, luau_types};

fn bounce_out(t: f64) -> f64 {
    const N: f64 = 7.5625;
    const D: f64 = 2.75;
    if t < 1.0 / D {
        N * t * t
    } else if t < 2.0 / D {
        let t = t - 1.5 / D;
        N * t * t + 0.75
    } else if t < 2.5 / D {
        let t = t - 2.25 / D;
        N * t * t + 0.9375
    } else {
        let t = t - 2.625 / D;
        N * t * t + 0.984375
    }
}

fn ease_in(style: EasingStyle, t: f64) -> f64 {
    use std::f64::consts::{FRAC_PI_2, TAU};
    match style {
        EasingStyle::Linear => t,
        EasingStyle::Sine => 1.0 - (t * FRAC_PI_2).cos(),
        EasingStyle::Quad => t * t,
        EasingStyle::Cubic => t * t * t,
        EasingStyle::Quart => t.powi(4),
        EasingStyle::Quint => t.powi(5),
        EasingStyle::Exponential => {
            if t <= 0.0 {
                0.0
            } else {
                2f64.powf(10.0 * t - 10.0)
            }
        }
        EasingStyle::Circular => 1.0 - (1.0 - t * t).max(0.0).sqrt(),
        EasingStyle::Back => {
            let overshoot = 1.70158;
            (overshoot + 1.0) * t * t * t - overshoot * t * t
        }
        EasingStyle::Elastic => {
            if t <= 0.0 || t >= 1.0 {
                t
            } else {
                -(2f64.powf(10.0 * t - 10.0)) * ((t * 10.0 - 10.75) * (TAU / 3.0)).sin()
            }
        }
        EasingStyle::Bounce => 1.0 - bounce_out(1.0 - t),
    }
}

pub fn ease(alpha: f64, style: EasingStyle, direction: EasingDirection) -> f64 {
    let t = alpha.clamp(0.0, 1.0);
    match direction {
        EasingDirection::In => ease_in(style, t),
        EasingDirection::Out => 1.0 - ease_in(style, 1.0 - t),
        EasingDirection::InOut => {
            if t < 0.5 {
                ease_in(style, t * 2.0) / 2.0
            } else {
                1.0 - ease_in(style, (1.0 - t) * 2.0) / 2.0
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TweenInfo {
    pub time: f32,
    pub style: EasingStyle,
    pub direction: EasingDirection,
    pub repeat_count: i32,
    pub reverses: bool,
    pub delay: f32,
}

impl Default for TweenInfo {
    fn default() -> Self {
        Self { time: 1.0, style: EasingStyle::default(), direction: EasingDirection::default(), repeat_count: 0, reverses: false, delay: 0.0 }
    }
}

impl TweenInfo {
    pub fn linear(time: f32) -> Self {
        Self { time, style: EasingStyle::Linear, ..Self::default() }
    }
}

impl UserData for TweenInfo {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "TweenInfo");
        fields.add_field_method_get("Time", |_, this| Ok(this.time));
        fields.add_field_method_get("EasingStyle", |_, this| Ok(this.style.to_item()));
        fields.add_field_method_get("EasingDirection", |_, this| Ok(this.direction.to_item()));
        fields.add_field_method_get("RepeatCount", |_, this| Ok(this.repeat_count));
        fields.add_field_method_get("Reverses", |_, this| Ok(this.reverses));
        fields.add_field_method_get("DelayTime", |_, this| Ok(this.delay));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| {
            Ok(format!("TweenInfo({}, {}, {}, {}, {}, {})", this.time, this.style.to_item().name(), this.direction.to_item().name(), this.repeat_count, this.reverses, this.delay))
        });
    }
}

impl FromLua for TweenInfo {
    fn from_lua(value: Value, _: &Lua) -> mlua::Result<Self> {
        match &value {
            Value::UserData(userdata) => userdata.borrow::<TweenInfo>().map(|info| *info),
            _ => Err(Error::FromLuaConversionError { from: value.type_name(), to: String::from("TweenInfo"), message: None }),
        }
    }
}

fn enum_argument<T: ShadeEnum + Default>(value: Value, label: &str) -> mlua::Result<T> {
    match lua_to_variant(&value) {
        Variant::Nil => Ok(T::default()),
        Variant::Enum(item) => T::from_item(item).ok_or_else(|| Error::runtime(format!("{} is not an {label}", item.full_name()))),
        _ => Err(Error::runtime(format!("expected an {label}, got {}", value.type_name()))),
    }
}

fn new_tween_info(
    _: &Lua,
    (time, style, direction, repeat_count, reverses, delay): (Option<f32>, Value, Value, Option<i32>, Option<bool>, Option<f32>),
) -> mlua::Result<TweenInfo> {
    let time = time.unwrap_or(1.0);
    if !time.is_finite() || time < 0.0 {
        return Err(Error::runtime("TweenInfo time must be a non-negative number"));
    }
    Ok(TweenInfo {
        time,
        style: enum_argument(style, "EasingStyle")?,
        direction: enum_argument(direction, "EasingDirection")?,
        repeat_count: repeat_count.unwrap_or(0).max(-1),
        reverses: reverses.unwrap_or(false),
        delay: delay.filter(|delay| delay.is_finite()).unwrap_or(0.0).max(0.0),
    })
}

pub static TWEEN_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "TweenService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("〰").scope(ServiceScope::Client).hidden(),
    properties: &[],
    new_state: shade_core::instance::classes::no_state_box,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackState {
    Begin,
    Playing,
    Paused,
    Completed,
    Cancelled,
}

impl PlaybackState {
    fn name(self) -> &'static str {
        match self {
            Self::Begin => "Begin",
            Self::Playing => "Playing",
            Self::Paused => "Paused",
            Self::Completed => "Completed",
            Self::Cancelled => "Cancelled",
        }
    }
}

struct Progress {
    playback: PlaybackState,
    elapsed: f32,
    starts: Vec<Variant>,
}

pub struct Tween {
    instance: Instance,
    info: TweenInfo,
    goals: Vec<(&'static str, Variant)>,
    progress: Mutex<Progress>,
    completed: GameBindableInput,
}

static ACTIVE: Mutex<Vec<Arc<Tween>>> = Mutex::new(Vec::new());

impl Tween {
    pub fn new(instance: Instance, info: TweenInfo, goals: Vec<(&'static str, Variant)>) -> Arc<Self> {
        Arc::new(Self {
            instance,
            info,
            goals,
            progress: Mutex::new(Progress { playback: PlaybackState::Begin, elapsed: 0.0, starts: Vec::new() }),
            completed: GameBindableInput::new("Completed"),
        })
    }

    pub fn playback(&self) -> PlaybackState {
        self.progress.lock().playback
    }

    pub fn play(self: &Arc<Self>) {
        {
            let mut progress = self.progress.lock();
            if progress.playback == PlaybackState::Playing {
                return;
            }
            if progress.playback != PlaybackState::Paused {
                progress.elapsed = 0.0;
                progress.starts = self
                    .goals
                    .iter()
                    .map(|(name, goal)| self.instance.get_property(name).unwrap_or_else(|_| goal.clone()))
                    .collect();
            }
            progress.playback = PlaybackState::Playing;
        }
        ACTIVE.lock().push(self.clone());
    }

    pub fn pause(&self) {
        let mut progress = self.progress.lock();
        if progress.playback == PlaybackState::Playing {
            progress.playback = PlaybackState::Paused;
        }
    }

    pub fn cancel(&self) {
        self.progress.lock().playback = PlaybackState::Cancelled;
    }

    fn advance(&self, delta: f32) -> bool {
        let (values, finished) = {
            let mut progress = self.progress.lock();
            if progress.playback != PlaybackState::Playing {
                return false;
            }
            progress.elapsed += delta;
            let info = self.info;
            let running = progress.elapsed - info.delay;
            if running < 0.0 {
                return true;
            }
            let legs = if info.reverses { 2.0 } else { 1.0 };
            let cycle = info.time.max(0.0) * legs;
            let cycles = if info.repeat_count < 0 { f32::INFINITY } else { (info.repeat_count + 1) as f32 };
            let (position, finished) = if cycle <= 0.0 || running >= cycle * cycles {
                (if info.reverses { 0.0 } else { 1.0 }, true)
            } else {
                let local = running % cycle;
                let forward = if info.time <= 0.0 { 1.0 } else { local / info.time };
                (if forward <= 1.0 { forward } else { 2.0 - forward }, false)
            };
            let alpha = ease(position as f64, info.style, info.direction);
            let values: Vec<(&'static str, Variant)> = self
                .goals
                .iter()
                .zip(progress.starts.iter())
                .map(|((name, goal), start)| (*name, start.lerp(goal, alpha)))
                .collect();
            if finished {
                progress.playback = PlaybackState::Completed;
            }
            (values, finished)
        };
        if let Err(error) = self.instance.set_properties(values) {
            bevy::log::warn!("tween on {} stopped: {error}", self.instance.full_name());
            self.cancel();
            return false;
        }
        if finished {
            self.completed.fire(vec![Variant::String(PlaybackState::Completed.name().into())]);
        }
        !finished
    }
}

pub fn advance_all(delta: f32, root: Option<&Instance>) {
    let tweens: Vec<Arc<Tween>> = ACTIVE.lock().clone();
    if tweens.is_empty() {
        return;
    }
    let mut finished = Vec::new();
    for tween in tweens {
        let alive = root.is_some_and(|root| tween.instance.root() == *root);
        if !alive || !tween.advance(delta) {
            finished.push(tween);
        }
    }
    ACTIVE.lock().retain(|tween| {
        !finished.iter().any(|done| Arc::ptr_eq(done, tween)) && tween.playback() == PlaybackState::Playing
    });
}

fn step_tweens(time: Res<Time>, game: Res<ActiveGame>) {
    advance_all(time.delta_secs(), game.0.as_ref());
}

pub struct LuaTween(pub Arc<Tween>);

impl UserData for LuaTween {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "Tween");
        fields.add_field_method_get("Instance", |_, this| Ok(this.0.instance.clone()));
        fields.add_field_method_get("PlaybackState", |_, this| Ok(this.0.playback().name()));
        fields.add_field_method_get("Completed", |_, this| Ok(LuaSignal(this.0.completed.clone())));
        fields.add_field_method_get("TweenInfo", |_, this| Ok(this.0.info));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Play", |_, this, ()| {
            this.0.play();
            Ok(())
        });
        methods.add_method("Pause", |_, this, ()| {
            this.0.pause();
            Ok(())
        });
        methods.add_method("Cancel", |_, this, ()| {
            this.0.cancel();
            Ok(())
        });
    }
}

fn create_tween(lua: &Lua, (_, instance, info, goals): (Instance, Instance, Value, Table)) -> mlua::Result<LuaTween> {
    let info = match &info {
        Value::Nil => TweenInfo::default(),
        Value::Number(_) | Value::Integer(_) => TweenInfo::linear(f32::from_lua(info.clone(), lua)?.max(0.0)),
        _ => TweenInfo::from_lua(info.clone(), lua).map_err(|_| Error::runtime("TweenService:Create expects a TweenInfo or a number of seconds"))?,
    };
    let mut resolved = Vec::new();
    for pair in goals.pairs::<String, Value>() {
        let (name, value) = pair?;
        let property = instance
            .class()
            .find_property(&name)
            .filter(|property| property.is_writable())
            .ok_or_else(|| Error::runtime(format!("{name} is not a tweenable property of {}", instance.class_name())))?;
        let goal = lua_to_variant(&value)
            .coerce(property.kind)
            .map_err(|message| Error::runtime(format!("Invalid goal for {name}: {message}")))?;
        resolved.push((property.name, goal));
    }
    Ok(LuaTween(Tween::new(instance, info, resolved)))
}

pub struct TweenExtension;

shade_core::shade_extension!(TweenExtension);

impl ShadeExtension for TweenExtension {
    fn name(&self) -> &'static str {
        "shade_tween"
    }

    fn classes(&self) -> Vec<&'static ClassDescriptor> {
        vec![&TWEEN_SERVICE]
    }

    fn lua_methods(&self, lua: &Lua, class: &'static ClassDescriptor) -> mlua::Result<Vec<(&'static str, Function)>> {
        if !std::ptr::eq(class, &TWEEN_SERVICE) {
            return Ok(Vec::new());
        }
        Ok(vec![
            ("Create", lua.create_function(create_tween)?),
            (
                "GetValue",
                lua.create_function(|_, (_, alpha, style, direction): (Instance, f64, Value, Value)| {
                    if !alpha.is_finite() {
                        return Err(Error::runtime("GetValue expects a finite alpha"));
                    }
                    Ok(ease(alpha, enum_argument(style, "EasingStyle")?, enum_argument(direction, "EasingDirection")?))
                })?,
            ),
        ])
    }

    fn setup_runtime(&self, lua: &Lua, _runtime: &RuntimeHandle) -> mlua::Result<()> {
        let library = lua.create_table()?;
        library.set("new", lua.create_function(new_tween_info)?)?;
        lua.globals().set("TweenInfo", library)
    }

    fn build(&self, app: &mut App) {
        app.add_systems(Update, step_tweens);
    }
}

luau_types!(shade_core::typedefs::TypeSection::Declarations, 100, r#"
declare extern type TweenInfo with
	Time: number
	EasingStyle: EnumEasingStyle
	EasingDirection: EnumEasingDirection
	RepeatCount: number
	Reverses: boolean
	DelayTime: number
end

declare TweenInfo: {
	new: (time: number?, easingStyle: EnumEasingStyle?, easingDirection: EnumEasingDirection?, repeatCount: number?, reverses: boolean?, delayTime: number?) -> TweenInfo,
}

declare extern type Tween with
	Instance: Instance
	TweenInfo: TweenInfo
	PlaybackState: "Begin" | "Playing" | "Paused" | "Completed" | "Cancelled"
	Completed: GameBindableInput<string>
	function Play(self): ()
	function Pause(self): ()
	function Cancel(self): ()
end
"#);

luau_types!(shade_core::typedefs::TypeSection::ClassMembers("TweenService"), 0, r#"
function Create(self, instance: Instance, info: TweenInfo | number, goals: { [string]: any }): Tween
function GetValue(self, alpha: number, easingStyle: EnumEasingStyle, easingDirection: EnumEasingDirection): number
"#);

#[cfg(test)]
mod tests {
    use super::*;
    use shade_core::instance::{ClassHandle, DataModel};

    #[test]
    fn tweens_update_properties_from_rust() {
        let game = DataModel::new(None);
        let camera = game.current_camera().unwrap();
        camera.set_field_of_view(40.0);
        let tween = Tween::new(camera.instance().clone(), TweenInfo::linear(1.0), vec![("FieldOfView", Variant::Number(80.0))]);
        tween.play();
        advance_all(0.5, Some(game.instance()));
        assert!((camera.field_of_view() - 60.0).abs() < 1e-3);
        advance_all(0.75, Some(game.instance()));
        assert_eq!(camera.field_of_view(), 80.0);
        assert_eq!(tween.playback(), PlaybackState::Completed);

        let info = TweenInfo { time: 1.0, style: EasingStyle::Quad, direction: EasingDirection::Out, repeat_count: 1, reverses: true, delay: 0.5 };
        let bouncing = Tween::new(camera.instance().clone(), info, vec![("FieldOfView", Variant::Number(100.0))]);
        bouncing.play();
        advance_all(0.4, Some(game.instance()));
        assert_eq!(camera.field_of_view(), 80.0, "the delay holds the start value");
        advance_all(0.6, Some(game.instance()));
        assert!((camera.field_of_view() - 95.0).abs() < 1e-3, "Quad Out at half way is 75% there, got {}", camera.field_of_view());
        advance_all(1.0, Some(game.instance()));
        assert!((camera.field_of_view() - 95.0).abs() < 1e-3, "reversing comes back the same way, got {}", camera.field_of_view());
        advance_all(3.0, Some(game.instance()));
        assert_eq!(camera.field_of_view(), 80.0, "a reversing tween ends where it started");
        assert_eq!(bouncing.playback(), PlaybackState::Completed);

        for style in [EasingStyle::Linear, EasingStyle::Sine, EasingStyle::Back, EasingStyle::Elastic, EasingStyle::Bounce, EasingStyle::Exponential, EasingStyle::Circular] {
            for direction in [EasingDirection::In, EasingDirection::Out, EasingDirection::InOut] {
                assert!(ease(0.0, style, direction).abs() < 1e-6 && (ease(1.0, style, direction) - 1.0).abs() < 1e-6, "{style:?} {direction:?} starts at 0 and ends at 1");
            }
        }
    }
}
