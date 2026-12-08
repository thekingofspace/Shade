pub mod announce;
pub mod capture;
pub mod client;
pub mod codec;
pub mod lua;
pub mod playback;
pub mod protocol;
pub mod recording;
pub mod routing;
pub mod server;
pub mod speaker;
pub mod storage;
pub mod ticker;

#[cfg(test)]
mod tests;

use shade_core::bevy::prelude::{App, Local, Update};
use shade_core::enums::EnumDescriptor;
use shade_core::extension::{HostKind, ShadeExtension};
use shade_core::instance::classes::SERVICE_INSTANCE;
use shade_core::instance::{ClassDescriptor, ClassMeta, Instance, ServiceScope};
use shade_core::mlua::{Function, Lua, Value};

shade_core::shade_enum! {
    pub enum VoiceTransmitMode: VOICE_TRANSMIT_MODE {
        VoiceActivation = 0,
        PushToTalk = 1,
        Open = 2,
    }
}

impl Default for VoiceTransmitMode {
    fn default() -> Self {
        Self::VoiceActivation
    }
}

shade_core::shade_enum! {
    pub enum VoiceRouting: VOICE_ROUTING {
        Everyone = 0,
        Groups = 1,
        Filter = 2,
        Manual = 3,
    }
}

impl Default for VoiceRouting {
    fn default() -> Self {
        Self::Everyone
    }
}

#[derive(Clone, PartialEq)]
pub struct VoiceChatState {
    pub transmit_mode: VoiceTransmitMode,
    pub activation_threshold: f32,
    pub bitrate: f32,
    pub microphone_open: bool,
    pub transmitting: bool,
    pub microphone_name: String,
}

impl Default for VoiceChatState {
    fn default() -> Self {
        Self {
            transmit_mode: VoiceTransmitMode::VoiceActivation,
            activation_threshold: 0.3,
            bitrate: codec::DEFAULT_BITRATE as f32,
            microphone_open: false,
            transmitting: false,
            microphone_name: String::new(),
        }
    }
}

shade_core::tracked_fields!(VoiceChatState {
    transmit_mode => "TransmitMode",
    activation_threshold => "ActivationThreshold",
    bitrate => "Bitrate",
    microphone_open => "MicrophoneOpen",
    transmitting => "Transmitting",
    microphone_name => "MicrophoneName",
});

pub static VOICE_CHAT_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "VoiceChatService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("*").scope(ServiceScope::Both),
    properties: &[
        shade_core::enum_property!(VoiceChatState, "TransmitMode", "Voice", transmit_mode, VoiceTransmitMode, VOICE_TRANSMIT_MODE),
        shade_core::number_property!(VoiceChatState, "ActivationThreshold", "Voice", activation_threshold, 0.0, 1.0),
        shade_core::number_property!(VoiceChatState, "Bitrate", "Voice", bitrate, 8000.0, 64000.0),
        shade_core::readonly_property!(VoiceChatState, "MicrophoneOpen", "Voice", Bool, |state| shade_core::instance::Variant::Bool(state.microphone_open)),
        shade_core::readonly_property!(VoiceChatState, "Transmitting", "Voice", Bool, |state| shade_core::instance::Variant::Bool(state.transmitting)),
        shade_core::readonly_property!(VoiceChatState, "MicrophoneName", "Voice", String, |state| shade_core::instance::Variant::String(state.microphone_name.clone())),
    ],
    new_state: || Box::new(VoiceChatState::default()),
};

pub fn shutdown_local() {
    capture::hub().stop();
    capture::hub().set_push_to_talk(false);
    ticker::stop_playbacks();
}

fn watch_play(mut playing: Local<bool>) {
    let now_playing = shade_core::extension::is_playing();
    if *playing && !now_playing && shade_core::extension::host().kind == HostKind::Studio {
        shutdown_local();
    }
    *playing = now_playing;
}

struct VoiceChatExtension;

impl ShadeExtension for VoiceChatExtension {
    fn name(&self) -> &'static str {
        "shade_voice_chat"
    }

    fn classes(&self) -> Vec<&'static ClassDescriptor> {
        vec![&VOICE_CHAT_SERVICE]
    }

    fn enums(&self) -> Vec<&'static EnumDescriptor> {
        vec![&VOICE_TRANSMIT_MODE, &VOICE_ROUTING]
    }

    fn icons(&self) -> Vec<(&'static str, &'static str)> {
        vec![("VoiceChatService", concat!(env!("CARGO_MANIFEST_DIR"), "/icons/VoiceChatService.svg"))]
    }

    fn lua_methods(&self, lua: &Lua, class: &'static ClassDescriptor) -> shade_core::mlua::Result<Vec<(&'static str, Function)>> {
        if !std::ptr::eq(class, &VOICE_CHAT_SERVICE) {
            return Ok(Vec::new());
        }
        lua::service_methods(lua)
    }

    fn index(&self, lua: &Lua, instance: &Instance, key: &str) -> shade_core::mlua::Result<Option<Value>> {
        if !std::ptr::eq(instance.class(), &VOICE_CHAT_SERVICE) {
            return Ok(None);
        }
        lua::index_member(lua, key)
    }

    fn scene_ended(&self, _scene: &str, _game: &Instance) {
        shutdown_local();
    }

    fn build(&self, app: &mut App) {
        app.add_systems(Update, watch_play);
    }
}

shade_core::shade_extension!(VoiceChatExtension);

shade_core::luau_types!(shade_core::typedefs::TypeSection::Declarations, 90, r#"
export type VoiceRoutingName = "Everyone" | "Groups" | "Filter" | "Manual"

export type VoiceChannelOptions = {
	Name: string?,
	Routing: (VoiceRoutingName | EnumVoiceRouting)?,
	FilterInterval: number?,
	Timeout: number?,
	Transmit: boolean?,
	DefaultPlayback: boolean?,
}

export type VoiceMicrophoneOptions = {
	Device: string?,
	TestTone: number?,
	TestFile: string?,
}

export type VoiceRecordingOptions = {
	Id: string?,
	MaxDuration: number?,
}

declare extern type VoiceRecording with
	Id: string
	SpeakerId: number
	Duration: number
	CreatedAt: number
	Size: number
	function Save(self, id: string?): ()
	function Play(self, target: Instance?, volume: number?): VoicePlayback
	function PlayInto(self, wiredSound: Instance, input: string, volume: number?): VoicePlayback
	function ToBuffer(self): buffer
end

declare extern type VoicePlayback with
	IsPlaying: boolean
	TimePosition: number
	Recording: VoiceRecording
	Ended: GameBindableInput<()>
	function Stop(self): ()
end

declare extern type VoiceRecorder with
	IsRecording: boolean
	Duration: number
	SpeakerId: number
	Stopped: GameBindableInput<VoiceRecording>
	function Stop(self): VoiceRecording
end

declare extern type VoiceSpeaker with
	Id: number
	IsLocal: boolean
	IsSpeaking: boolean
	Level: number
	Volume: number
	Muted: boolean
	MutedByServer: boolean
	Channel: VoiceClientChannel?
	SpeakingChanged: GameBindableInput<boolean>
	MutedChanged: GameBindableInput<boolean>
	function BindSound(self, sound: Instance): ()
	function UnbindSound(self, sound: Instance): boolean
	function GetSounds(self): { Instance }
	function BindGraphInput(self, wiredSound: Instance, input: string): ()
	function UnbindGraphInput(self, wiredSound: Instance, input: string): boolean
	function BindParameter(self, wiredSound: Instance, parameter: string, source: ("Level" | "Speaking")?): ()
	function UnbindParameter(self, wiredSound: Instance, parameter: string): boolean
	function StartRecording(self, options: VoiceRecordingOptions?): VoiceRecorder
end

declare extern type VoiceClientChannel with
	Name: string
	IsOpen: boolean
	Connection: ClientConnection
	Transmit: boolean
	DefaultPlayback: boolean
	IsMuted: boolean
	SpeakerAdded: GameBindableInput<VoiceSpeaker>
	SpeakerRemoved: GameBindableInput<VoiceSpeaker>
	RecordingReceived: GameBindableInput<VoiceRecording>
	MutedChanged: GameBindableInput<boolean>
	Disconnected: GameBindableInput<string>
	function GetSpeakers(self): { VoiceSpeaker }
	function GetSpeaker(self, id: number): VoiceSpeaker?
	function Disconnect(self, reason: string?): ()
end

declare extern type VoiceServerChannel with
	Name: string
	IsOpen: boolean
	Connection: ServerConnection
	Routing: EnumVoiceRouting
	FilterInterval: number
	SpeakerJoined: GameBindableInput<RemoteClient>
	SpeakerLeft: GameBindableInput<RemoteClient, string>
	SpeakingChanged: GameBindableInput<RemoteClient, boolean>
	Closed: GameBindableInput<string>
	function GetSpeakers(self): { RemoteClient }
	function IsSpeaking(self, client: RemoteClient): boolean
	function GetLevel(self, client: RemoteClient): number
	function SetMuted(self, client: RemoteClient, muted: boolean): ()
	function IsMuted(self, client: RemoteClient): boolean
	function SetDeafened(self, client: RemoteClient, deafened: boolean): ()
	function IsDeafened(self, client: RemoteClient): boolean
	function SetGroup(self, client: RemoteClient, group: string?): ()
	function GetGroup(self, client: RemoteClient): string?
	function SetListeners(self, speaker: RemoteClient, listeners: { RemoteClient }?): ()
	function GetListeners(self, speaker: RemoteClient): { RemoteClient }?
	function SetFilter(self, filter: ((speaker: RemoteClient, listener: RemoteClient) -> boolean)?): ()
	function Refresh(self): ()
	function CanHear(self, listener: RemoteClient, speaker: RemoteClient): boolean
	function Remove(self, client: RemoteClient, reason: string?): boolean
	function StartRecording(self, speaker: RemoteClient, options: VoiceRecordingOptions?): VoiceRecorder
	function SendRecording(self, recording: VoiceRecording | string, target: (RemoteClient | { RemoteClient })?): number
	function Disconnect(self, reason: string?): ()
end
"#);

shade_core::luau_types!(shade_core::typedefs::TypeSection::ClassMembers("VoiceChatService"), 0, r#"
LocalSpeaker: VoiceSpeaker
MicrophoneLevel: number
PushToTalk: boolean
function OpenChannel(self, connection: ServerConnection, options: VoiceChannelOptions?): VoiceServerChannel
function OpenChannel(self, connection: ClientConnection, options: VoiceChannelOptions?): VoiceClientChannel
function GetChannels(self): { VoiceServerChannel | VoiceClientChannel }
function StartMicrophone(self, options: VoiceMicrophoneOptions?): string
function StopMicrophone(self): ()
function SetPushToTalk(self, talking: boolean): ()
function GetInputDevices(self): { string }
function LoadRecording(self, id: string): VoiceRecording?
function DeleteRecording(self, id: string): boolean
function ListRecordings(self): { string }
function LoadRecordingFromBuffer(self, data: buffer): VoiceRecording
"#);
