use player_render::audio_visualization_filter;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

pub const HD_AUDIO_PASSTHROUGH_CODECS: &str = "ac3,eac3,dts,dts-hd,truehd";

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Open(Vec<PathBuf>),
    Seek(f64),
    TogglePause,
    SetPaused(bool),
    ToggleMute,
    SetSpeed(f64),
    Next,
    Previous,
    Select(usize),
    SeekAbsolute(f64),
    Volume(f64),
    AudioTrack(u32),
    SetAudioVisualization { enabled: bool, audio_track_id: u32 },
    SetAudioPassthrough(bool),
    SubtitleTrack(u32),
    TogglePlaylist,
    ToggleFullscreen,
    Stop,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlaybackControl {
    FrameStep(bool),
    SecondarySubtitle(u32),
    Rotation(u16),
    ReplayGain(u8),
    Deband(bool),
    Equalizer(u8),
    Flip(bool),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VideoControl {
    Stereo3d(u8),
    Panorama360(u8),
    PanoramaYaw(f64),
    PanoramaPitch(f64),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    Load(PathBuf),
    LoadPlaylist(Arc<Vec<PathBuf>>),
    PlayPlaylistIndex(usize),
    Pause(bool),
    Mute(bool),
    Seek(f64),
    Speed(f64),
    SeekAbsolute(f64),
    Volume(f64),
    AudioTrack(u32),
    SubtitleTrack(u32),
    Stop,
    Quit,
    Engine(Vec<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscKind {
    Dvd,
    BluRay,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscNavigationAction {
    Menu,
    Popup,
    Up,
    Down,
    Left,
    Right,
    Select,
    Previous,
}

fn has_iso9660_descriptor_set(file: &mut std::fs::File) -> bool {
    use std::io::{Read, Seek, SeekFrom};

    const SECTOR_SIZE: u64 = 2_048;
    const FIRST_DESCRIPTOR_SECTOR: u64 = 16;
    // Bound metadata-only probing while allowing descriptor sets with boot and
    // supplementary descriptors before the required terminator.
    const MAX_DESCRIPTORS: u64 = 256;

    let Ok(image_len) = file.metadata().map(|metadata| metadata.len()) else {
        return false;
    };
    let mut has_primary = false;
    for index in 0..MAX_DESCRIPTORS {
        let mut descriptor = [0_u8; SECTOR_SIZE as usize];
        if file
            .seek(SeekFrom::Start(
                (FIRST_DESCRIPTOR_SECTOR + index) * SECTOR_SIZE,
            ))
            .and_then(|_| file.read_exact(&mut descriptor))
            .is_err()
            || descriptor[1..6] != *b"CD001"
            || descriptor[6] != 1
        {
            return false;
        }

        match descriptor[0] {
            1 if !has_primary => {
                let volume_blocks = u32::from_le_bytes(descriptor[80..84].try_into().unwrap());
                let volume_blocks_be = u32::from_be_bytes(descriptor[84..88].try_into().unwrap());
                let logical_block_size =
                    u16::from_le_bytes(descriptor[128..130].try_into().unwrap());
                let logical_block_size_be =
                    u16::from_be_bytes(descriptor[130..132].try_into().unwrap());
                if descriptor[7] != 0
                    || volume_blocks == 0
                    || volume_blocks != volume_blocks_be
                    || logical_block_size != logical_block_size_be
                    || logical_block_size != SECTOR_SIZE as u16
                    || u64::from(volume_blocks)
                        .checked_mul(SECTOR_SIZE)
                        .is_none_or(|volume_len| volume_len > image_len)
                {
                    return false;
                }
                has_primary = true;
            }
            1 => return false,
            255 => return has_primary && descriptor[7..].iter().all(|byte| *byte == 0),
            _ => {}
        }
    }
    false
}

fn udf_descriptor_crc(bytes: &[u8]) -> u16 {
    let mut crc = 0_u16;
    for byte in bytes {
        crc ^= u16::from(*byte) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

fn has_udf_volume_descriptor_sequence(
    file: &mut std::fs::File,
    extent_location: u32,
    extent_len: u32,
) -> bool {
    use std::io::{Read, Seek, SeekFrom};

    const SECTOR_SIZE: u64 = 2_048;
    const MIN_DESCRIPTOR_SECTORS: u64 = 16;
    const MAX_DESCRIPTORS: u64 = 256;

    let extent_len = u64::from(extent_len);
    if extent_len % SECTOR_SIZE != 0 {
        return false;
    }
    let descriptor_count = extent_len / SECTOR_SIZE;
    if descriptor_count < MIN_DESCRIPTOR_SECTORS {
        return false;
    }
    let descriptors_to_scan = descriptor_count.min(MAX_DESCRIPTORS);

    let mut has_primary = false;
    let mut has_partition = false;
    let mut has_logical_volume = false;
    for index in 0..descriptors_to_scan {
        let sector = u64::from(extent_location) + index;
        let mut descriptor = [0_u8; SECTOR_SIZE as usize];
        if file
            .seek(SeekFrom::Start(sector * SECTOR_SIZE))
            .and_then(|_| file.read_exact(&mut descriptor))
            .is_err()
        {
            return false;
        }

        let tag = &descriptor[..16];
        let identifier = u16::from_le_bytes([tag[0], tag[1]]);
        let version = u16::from_le_bytes([tag[2], tag[3]]);
        let checksum = tag
            .iter()
            .enumerate()
            .filter(|(offset, _)| *offset != 4)
            .fold(0_u8, |sum, (_, byte)| sum.wrapping_add(*byte));
        let crc_len = usize::from(u16::from_le_bytes([tag[10], tag[11]]));
        let expected_crc = u16::from_le_bytes([tag[8], tag[9]]);
        if !matches!(identifier, 1 | 3 | 4 | 5 | 6 | 7 | 8 | 9)
            || !matches!(version, 2 | 3)
            || tag[4] != checksum
            || tag[5] != 0
            || u64::from(u32::from_le_bytes(tag[12..16].try_into().unwrap())) != sector
            || crc_len > descriptor.len() - 16
            || (crc_len == 0 && expected_crc != 0)
            || (crc_len > 0 && udf_descriptor_crc(&descriptor[16..16 + crc_len]) != expected_crc)
        {
            return false;
        }

        match identifier {
            1 => has_primary = true,
            5 => has_partition = true,
            6 => has_logical_volume = true,
            8 => {
                return has_primary
                    && has_partition
                    && has_logical_volume
                    && descriptor[16..].iter().all(|byte| *byte == 0);
            }
            _ => {}
        }
    }
    false
}

fn has_udf_anchor_descriptor(file: &mut std::fs::File) -> bool {
    use std::io::{Read, Seek, SeekFrom};

    const SECTOR_SIZE: u64 = 2_048;
    const ANCHOR_SECTOR: u64 = 256;
    const ANCHOR_SIZE: usize = 512;

    let Ok(image_len) = file.metadata().map(|metadata| metadata.len()) else {
        return false;
    };
    let mut anchor = [0_u8; ANCHOR_SIZE];
    if file
        .seek(SeekFrom::Start(ANCHOR_SECTOR * SECTOR_SIZE))
        .and_then(|_| file.read_exact(&mut anchor))
        .is_err()
    {
        return false;
    }

    let tag = &anchor[..16];
    let tag_checksum = tag
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != 4)
        .fold(0_u8, |sum, (_, byte)| sum.wrapping_add(*byte));
    let descriptor_crc_len = u16::from_le_bytes([tag[10], tag[11]]) as usize;
    if u16::from_le_bytes([tag[0], tag[1]]) != 2
        || !matches!(u16::from_le_bytes([tag[2], tag[3]]), 2 | 3)
        || tag[4] != tag_checksum
        || tag[5] != 0
        || u32::from_le_bytes(tag[12..16].try_into().unwrap()) != ANCHOR_SECTOR as u32
        || descriptor_crc_len > ANCHOR_SIZE - 16
    {
        return false;
    }

    let expected_crc = u16::from_le_bytes([tag[8], tag[9]]);
    if descriptor_crc_len == 0 {
        if expected_crc != 0 {
            return false;
        }
    } else if udf_descriptor_crc(&anchor[16..16 + descriptor_crc_len]) != expected_crc {
        return false;
    }

    // ECMA-167 3/10.2 defines two extent descriptors after the tag. The main
    // descriptor sequence must be complete, bounded, and wholly inside the image.
    if anchor[32..].iter().any(|byte| *byte != 0) {
        return false;
    }
    let raw_extent_len = u32::from_le_bytes(anchor[16..20].try_into().unwrap());
    if raw_extent_len >= (1 << 30) {
        return false;
    }
    let extent_len = u64::from(raw_extent_len);
    let extent_location = u32::from_le_bytes(anchor[20..24].try_into().unwrap()) as u64;
    let extent_start = extent_location.saturating_mul(SECTOR_SIZE);
    let Some(extent_end) = extent_start.checked_add(extent_len) else {
        return false;
    };
    extent_end <= image_len
        && has_udf_volume_descriptor_sequence(file, extent_location as u32, raw_extent_len)
}

impl DiscNavigationAction {
    pub fn from_ui_action(name: &str) -> Option<Self> {
        Some(match name {
            "disc-menu" => Self::Menu,
            "disc-popup" => Self::Popup,
            "disc-up" => Self::Up,
            "disc-down" => Self::Down,
            "disc-left" => Self::Left,
            "disc-right" => Self::Right,
            "disc-select" => Self::Select,
            "disc-back" => Self::Previous,
            _ => return None,
        })
    }

    fn command(self) -> &'static str {
        match self {
            Self::Menu => "menu",
            Self::Popup => "popup",
            Self::Up => "up",
            Self::Down => "down",
            Self::Left => "left",
            Self::Right => "right",
            Self::Select => "select",
            Self::Previous => "prev",
        }
    }
}

impl DiscKind {
    pub fn validate_source(self, source: &Path) -> Result<(), &'static str> {
        if source.is_dir() {
            return self.validate_folder(source);
        }
        if !source.is_file() {
            return Err("Choose an existing disc folder or ISO image");
        }
        if !source
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("iso"))
        {
            return Err("Choose a DVD or Blu-ray folder or .iso image");
        }

        let mut file = std::fs::File::open(source).map_err(|_| "Could not read the disc image")?;
        let has_iso9660 = has_iso9660_descriptor_set(&mut file);
        let has_udf_anchor = has_udf_anchor_descriptor(&mut file);
        if has_iso9660 || has_udf_anchor {
            Ok(())
        } else {
            Err("This .iso file has no supported ISO9660 or UDF volume descriptor")
        }
    }

    pub fn validate_folder(self, device: &Path) -> Result<(), &'static str> {
        if !device.is_dir() {
            return Err("Choose an existing disc folder");
        }
        use std::io::Read;
        let has_signature = |path: &Path, signature: &[u8]| {
            let Ok(mut file) = std::fs::File::open(path) else {
                return false;
            };
            let mut prefix = vec![0; signature.len()];
            file.read_exact(&mut prefix).is_ok() && prefix == signature
        };
        let has_dvd_video = [
            device.join("VIDEO_TS/VIDEO_TS.IFO"),
            device.join("VIDEO_TS.IFO"),
        ]
        .iter()
        .any(|path| has_signature(path, b"DVDVIDEO-VMG"));
        let has_bluray_header = |path: &Path| {
            let Ok(mut file) = std::fs::File::open(path) else {
                return false;
            };
            let mut header = [0; 8];
            file.read_exact(&mut header).is_ok()
                && &header[..4] == b"INDX"
                && header[4..].iter().all(u8::is_ascii_digit)
        };
        let has_bluray_index = [device.join("BDMV/index.bdmv"), device.join("index.bdmv")]
            .iter()
            .any(|path| has_bluray_header(path));
        match self {
            Self::Dvd if has_dvd_video => Ok(()),
            Self::BluRay if has_bluray_index => Ok(()),
            Self::Dvd => Err("This folder does not contain a DVD VIDEO_TS.IFO structure"),
            Self::BluRay => Err("This folder does not contain a Blu-ray BDMV/index.bdmv structure"),
        }
    }
}

#[derive(Debug)]
pub struct UiState {
    pub playlist: Arc<Vec<PathBuf>>,
    pub loaded: bool,
    pub paused: bool,
    pub muted: bool,
    pub audio_visualization: bool,
    pub audio_passthrough: bool,
    pub duration: f64,
    pub selected: usize,
    pub playlist_visible: bool,
    pub fullscreen: bool,
    pub video_control: Box<VideoControlState>,
}

#[derive(Debug, Default)]
pub struct VideoControlState {
    panorama_angles: Option<(f32, f32)>,
}

fn empty_playlist() -> Arc<Vec<PathBuf>> {
    static EMPTY: OnceLock<Arc<Vec<PathBuf>>> = OnceLock::new();
    Arc::clone(EMPTY.get_or_init(|| Arc::new(Vec::new())))
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            playlist: empty_playlist(),
            loaded: false,
            paused: false,
            muted: false,
            audio_visualization: false,
            audio_passthrough: false,
            duration: 0.0,
            video_control: Box::default(),
            selected: 0,
            playlist_visible: false,
            fullscreen: false,
        }
    }
}

impl Action {
    /// Route only supported playback controls; video controls stay on their typed path.
    pub fn control(name: &str, value: f64) -> Option<PlaybackControl> {
        PlaybackControl::from_ui_action(name, value)
    }
}

impl PlaybackControl {
    /// Map only supported desktop controls; no arbitrary engine command input.
    pub fn from_ui_action(name: &str, value: f64) -> Option<Self> {
        let control = match name {
            "frame-step" => PlaybackControl::FrameStep(false),
            "frame-back-step" => PlaybackControl::FrameStep(true),
            "secondary-subtitle"
                if value.is_finite()
                    && value >= 0.0
                    && value <= u32::MAX as f64
                    && value.fract() == 0.0 =>
            {
                PlaybackControl::SecondarySubtitle(value as u32)
            }
            "rotation" if [0.0, 90.0, 180.0, 270.0].contains(&value) => {
                PlaybackControl::Rotation(value as u16)
            }
            "flip-vertical" => PlaybackControl::Flip(true),
            "flip-horizontal" => PlaybackControl::Flip(false),
            "replaygain" if [0.0, 1.0, 2.0].contains(&value) => {
                PlaybackControl::ReplayGain(value as u8)
            }
            "deband" if [0.0, 1.0].contains(&value) => PlaybackControl::Deband(value == 1.0),
            "equalizer" if [0.0, 1.0, 2.0].contains(&value) => {
                PlaybackControl::Equalizer(value as u8)
            }
            _ => return None,
        };
        Some(control)
    }
}

impl VideoControl {
    pub fn from_ui_action(name: &str, value: f64) -> Option<Self> {
        match name {
            "stereo-3d"
                if value.is_finite() && (0.0..=6.0).contains(&value) && value.fract() == 0.0 =>
            {
                Some(Self::Stereo3d(value as u8))
            }
            "panorama-360"
                if value.is_finite() && (0.0..=6.0).contains(&value) && value.fract() == 0.0 =>
            {
                Some(Self::Panorama360(value as u8))
            }
            "panorama-yaw" if value.is_finite() && (-180.0..=180.0).contains(&value) => {
                Some(Self::PanoramaYaw(value))
            }
            "panorama-pitch" if value.is_finite() && (-180.0..=180.0).contains(&value) => {
                Some(Self::PanoramaPitch(value))
            }
            _ => None,
        }
    }

    fn command(self) -> Option<Vec<String>> {
        match self {
            Self::Stereo3d(0) | Self::Panorama360(0) => Some(vec![
                "vf".into(),
                "remove".into(),
                if matches!(self, Self::Stereo3d(_)) {
                    "@foxide-stereo3d"
                } else {
                    "@foxide-panorama360"
                }
                .into(),
            ]),
            Self::Stereo3d(mode @ 1..=6) => {
                let (input, output) = match mode {
                    1 => ("sbsl", "arcd"),
                    2 => ("sbsl", "abl"),
                    3 => ("sbsr", "arcd"),
                    4 => ("sbsr", "sbsl"),
                    5 => ("abl", "arcd"),
                    6 => ("abl", "sbsl"),
                    _ => unreachable!(),
                };
                Some(vec![
                    "vf".into(),
                    "add".into(),
                    format!("@foxide-stereo3d:lavfi=[stereo3d=in={input}:out={output}]"),
                ])
            }
            Self::Panorama360(mode @ 1..=6) => {
                let (yaw, pitch) = match mode {
                    1 => (0.0, 0.0),
                    2 => (-90.0, 0.0),
                    3 => (90.0, 0.0),
                    4 => (180.0, 0.0),
                    5 => (0.0, 45.0),
                    6 => (0.0, -45.0),
                    _ => unreachable!(),
                };
                Some(panorama_filter_command(yaw, pitch))
            }
            Self::PanoramaYaw(_) | Self::PanoramaPitch(_) => None,
            _ => None,
        }
    }
}

#[inline(never)]
fn panorama_filter_command(yaw: f64, pitch: f64) -> Vec<String> {
    vec![
        "vf".into(),
        "add".into(),
        format!(
            "@foxide-panorama360:lavfi=[v360=input=e:output=flat:w=1280:h=720:h_fov=90:v_fov=60:yaw={yaw}:pitch={pitch}]"
        ),
    ]
}

impl PlaybackControl {
    // Keep optional feature command construction out of the existing hot dispatch path.
    #[inline(never)]
    fn command(self) -> Option<Vec<String>> {
        match self {
            Self::Equalizer(preset) if preset <= 2 => Some(vec![
                "af".into(),
                "set".into(),
                [
                    "",
                    "lavfi=[equalizer=f=100:t=o:w=2:g=6]",
                    "lavfi=[equalizer=f=3000:t=o:w=2:g=4]",
                ][preset as usize]
                    .into(),
            ]),
            Self::Deband(enabled) => Some(vec![
                "set".into(),
                "deband".into(),
                if enabled { "yes" } else { "no" }.into(),
            ]),
            Self::ReplayGain(mode) if mode <= 2 => Some(vec![
                "set".into(),
                "replaygain".into(),
                ["no", "track", "album"][mode as usize].into(),
            ]),
            Self::Rotation(angle) if [0, 90, 180, 270].contains(&angle) => {
                Some(vec!["set".into(), "video-rotate".into(), angle.to_string()])
            }
            Self::Flip(vertical) => Some(vec![
                "vf".into(),
                "toggle".into(),
                if vertical {
                    "@foxide-vflip:vflip"
                } else {
                    "@foxide-hflip:hflip"
                }
                .into(),
            ]),
            Self::SecondarySubtitle(id) => Some(vec![
                "set".into(),
                "secondary-sid".into(),
                if id == 0 { "no".into() } else { id.to_string() },
            ]),
            Self::FrameStep(backward) => Some(vec![
                if backward {
                    "frame-back-step"
                } else {
                    "frame-step"
                }
                .into(),
            ]),
            _ => None,
        }
    }
}

impl UiState {
    pub fn open_disc(&mut self, kind: DiscKind, device: PathBuf) -> Vec<Effect> {
        self.playlist = Arc::new(vec![device.clone()]);
        self.selected = 0;
        self.loaded = false;
        let (device_option, protocol) = match kind {
            DiscKind::Dvd => ("dvd-device", "dvd://"),
            DiscKind::BluRay => ("bluray-device", "bd://"),
        };
        vec![
            Effect::Engine(vec![
                "set".into(),
                device_option.into(),
                device.to_string_lossy().into_owned(),
            ]),
            Effect::Engine(vec!["set".into(), "disc-menu".into(), "yes".into()]),
            Effect::Engine(vec!["loadfile".into(), protocol.into(), "replace".into()]),
        ]
    }

    pub fn disc_navigation(&self, action: DiscNavigationAction) -> Vec<Effect> {
        if !self.loaded {
            return Vec::new();
        }
        vec![Effect::Engine(vec![
            "discnav".into(),
            action.command().into(),
        ])]
    }

    /// Stable queue indices keep filtered selection attached to the original file.
    pub fn filtered_indices(&self, query: &str) -> Vec<usize> {
        let query = query.trim().to_lowercase();
        self.playlist
            .iter()
            .enumerate()
            .filter(|(_, path)| {
                query.is_empty()
                    || path
                        .file_name()
                        .unwrap_or(path.as_os_str())
                        .to_string_lossy()
                        .to_lowercase()
                        .contains(&query)
            })
            .map(|(index, _)| index)
            .collect()
    }

    #[inline]
    pub fn confirm_loaded(&mut self, duration: f64) {
        self.loaded = true;
        self.duration = if duration.is_finite() {
            duration.max(0.0)
        } else {
            0.0
        };
    }

    pub fn sync_playlist_position(&mut self, index: usize) -> bool {
        if index >= self.playlist.len() {
            return false;
        }
        self.selected = index;
        true
    }

    pub fn sync_audio_passthrough(&mut self, audio_spdif: &str, audio_exclusive: &str) -> bool {
        let enabled = audio_spdif == HD_AUDIO_PASSTHROUGH_CODECS && audio_exclusive == "yes";
        let changed = self.audio_passthrough != enabled;
        self.audio_passthrough = enabled;
        changed
    }

    #[inline]
    pub fn dispatch(&mut self, action: Action) -> Vec<Effect> {
        match action {
            Action::Open(files) => {
                if files.is_empty() {
                    return Vec::new();
                }
                self.audio_visualization = false;
                self.playlist = Arc::new(files);
                self.selected = 0;
                self.loaded = false;
                vec![Effect::LoadPlaylist(self.playlist.clone())]
            }
            Action::TogglePause if self.loaded => vec![Effect::Pause(!self.paused)],
            Action::SetPaused(paused) if self.loaded => {
                vec![Effect::Pause(paused)]
            }
            Action::ToggleMute => vec![Effect::Mute(!self.muted)],
            Action::Seek(value) if self.loaded && value.is_finite() => vec![Effect::Seek(value)],
            Action::SetSpeed(value)
                if self.loaded && value.is_finite() && (0.25..=4.0).contains(&value) =>
            {
                vec![Effect::Speed(value)]
            }
            Action::Next if self.selected + 1 < self.playlist.len() => {
                self.select(self.selected + 1)
            }
            Action::Previous if self.selected > 0 => self.select(self.selected - 1),
            Action::Select(index) if index < self.playlist.len() => self.select(index),
            Action::SeekAbsolute(value) if self.loaded && value.is_finite() => {
                vec![Effect::SeekAbsolute(value.clamp(0.0, self.duration))]
            }
            Action::Volume(value) if value.is_finite() && (0.0..=100.0).contains(&value) => {
                vec![Effect::Volume(value)]
            }
            Action::AudioTrack(id) if self.loaded && id > 0 => vec![Effect::AudioTrack(id)],
            Action::SetAudioVisualization {
                enabled,
                audio_track_id,
            } => self.set_audio_visualization(enabled, audio_track_id),
            Action::SetAudioPassthrough(enabled) if self.loaded => vec![
                Effect::Engine(vec![
                    "set".into(),
                    "audio-spdif".into(),
                    if enabled {
                        HD_AUDIO_PASSTHROUGH_CODECS.into()
                    } else {
                        "no".into()
                    },
                ]),
                Effect::Engine(vec![
                    "set".into(),
                    "audio-exclusive".into(),
                    if enabled { "yes" } else { "no" }.into(),
                ]),
            ],
            Action::SubtitleTrack(id) if self.loaded => vec![Effect::SubtitleTrack(id)],
            Action::TogglePlaylist => {
                self.playlist_visible = !self.playlist_visible;
                Vec::new()
            }
            Action::ToggleFullscreen => {
                self.fullscreen = !self.fullscreen;
                Vec::new()
            }
            Action::Stop => {
                self.loaded = false;
                self.paused = false;
                self.audio_visualization = false;
                vec![Effect::Stop]
            }
            Action::Quit => vec![Effect::Quit],
            _ => Vec::new(),
        }
    }

    pub fn dispatch_playback_control(&self, control: PlaybackControl) -> Vec<Effect> {
        if !self.loaded {
            return Vec::new();
        }
        control.command().map(Effect::Engine).into_iter().collect()
    }

    #[cold]
    #[inline(never)]
    fn set_audio_visualization(&mut self, enabled: bool, audio_track_id: u32) -> Vec<Effect> {
        match (enabled, self.loaded, audio_track_id > 0) {
            (true, true, true) => {
                self.audio_visualization = true;
                vec![Effect::Engine(vec![
                    "set".into(),
                    "lavfi-complex".into(),
                    audio_visualization_filter(audio_track_id),
                ])]
            }
            (false, true, _) => {
                self.audio_visualization = false;
                vec![Effect::Engine(vec![
                    "set".into(),
                    "lavfi-complex".into(),
                    String::new(),
                ])]
            }
            _ => Vec::new(),
        }
    }

    fn select(&mut self, index: usize) -> Vec<Effect> {
        self.audio_visualization = false;
        self.selected = index;
        vec![Effect::PlayPlaylistIndex(index)]
    }

    pub fn dispatch_video_control(&mut self, control: VideoControl) -> Vec<Effect> {
        if !self.loaded {
            return Vec::new();
        }
        match control {
            VideoControl::Panorama360(_)
            | VideoControl::PanoramaYaw(_)
            | VideoControl::PanoramaPitch(_) => self.video_control.panorama(control),
            _ => control.command().map(Effect::Engine).into_iter().collect(),
        }
    }

    pub fn reset_video_control_state(&mut self) {
        *self.video_control = VideoControlState::default();
    }
}

impl VideoControlState {
    #[inline(never)]
    fn panorama(&mut self, control: VideoControl) -> Vec<Effect> {
        match control {
            VideoControl::Panorama360(mode) => {
                self.panorama_angles = match mode {
                    0 => None,
                    1 => Some((0.0, 0.0)),
                    2 => Some((-90.0, 0.0)),
                    3 => Some((90.0, 0.0)),
                    4 => Some((180.0, 0.0)),
                    5 => Some((0.0, 45.0)),
                    6 => Some((0.0, -45.0)),
                    _ => return Vec::new(),
                };
                control.command().map(Effect::Engine).into_iter().collect()
            }
            VideoControl::PanoramaYaw(delta) => {
                let Some((yaw, pitch)) = self.panorama_angles else {
                    return Vec::new();
                };
                let yaw = (f64::from(yaw) + delta + 180.0).rem_euclid(360.0) - 180.0;
                let yaw = yaw as f32;
                self.panorama_angles = Some((yaw, pitch));
                vec![Effect::Engine(panorama_filter_command(
                    f64::from(yaw),
                    f64::from(pitch),
                ))]
            }
            VideoControl::PanoramaPitch(delta) => {
                let Some((yaw, pitch)) = self.panorama_angles else {
                    return Vec::new();
                };
                let pitch = (f64::from(pitch) + delta).clamp(-89.0, 89.0) as f32;
                self.panorama_angles = Some((yaw, pitch));
                vec![Effect::Engine(panorama_filter_command(
                    f64::from(yaw),
                    f64::from(pitch),
                ))]
            }
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Action, DiscKind, DiscNavigationAction, Effect, UiState, VideoControl, udf_descriptor_crc,
    };

    fn udf_test_descriptor(identifier: u16, location: u32) -> [u8; 2_048] {
        let mut descriptor = [0_u8; 2_048];
        descriptor[0..2].copy_from_slice(&identifier.to_le_bytes());
        descriptor[2..4].copy_from_slice(&2_u16.to_le_bytes());
        descriptor[12..16].copy_from_slice(&location.to_le_bytes());
        if identifier != 8 {
            descriptor[10..12].copy_from_slice(&2_u16.to_le_bytes());
            descriptor[16..18].copy_from_slice(&identifier.to_le_bytes());
            let crc = udf_descriptor_crc(&descriptor[16..18]);
            descriptor[8..10].copy_from_slice(&crc.to_le_bytes());
        }
        descriptor[4] = descriptor[..16]
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != 4)
            .fold(0_u8, |sum, (_, byte)| sum.wrapping_add(*byte));
        descriptor
    }
    use std::path::PathBuf;

    use std::sync::Arc;

    #[test]
    fn empty_playlist_open_has_no_load_effect_and_shares_empty_storage() {
        let mut first = UiState::default();
        let mut second = UiState::default();

        assert!(first.dispatch(Action::Open(Vec::new())).is_empty());
        assert!(second.dispatch(Action::Open(Vec::new())).is_empty());
        assert!(Arc::ptr_eq(&first.playlist, &second.playlist));
    }

    #[test]
    fn opening_an_empty_selection_does_not_discard_the_active_track() {
        let mut state = UiState::default();
        state.dispatch(Action::Open(vec!["playing.flac".into()]));
        state.confirm_loaded(180.0);
        state.paused = true;

        assert!(state.dispatch(Action::Open(Vec::new())).is_empty());

        assert_eq!(
            state.playlist.as_ref(),
            &[std::path::PathBuf::from("playing.flac")]
        );
        assert!(state.loaded);
        assert!(state.paused);
        assert_eq!(state.duration, 180.0);
        assert_eq!(state.selected, 0);
    }
    #[test]
    fn inactive_visualization_keeps_open_select_and_stop_actions_on_their_normal_path() {
        let first = PathBuf::from("first.flac");
        let second = PathBuf::from("second.flac");
        let mut state = UiState::default();

        assert_eq!(
            state.dispatch(Action::Open(vec![first.clone(), second.clone()])),
            vec![Effect::LoadPlaylist(Arc::new(vec![first, second.clone()]))]
        );
        state.confirm_loaded(60.0);
        assert_eq!(
            state.dispatch(Action::Select(1)),
            vec![Effect::PlayPlaylistIndex(1)]
        );
        state.confirm_loaded(60.0);
        assert_eq!(state.dispatch(Action::Stop), vec![Effect::Stop]);
        assert!(!state.audio_visualization);
    }

    #[test]
    fn music_visualization_splits_audio_to_output_and_rendered_waveform() {
        let mut state = UiState::default();
        assert!(
            state
                .dispatch(Action::SetAudioVisualization {
                    enabled: true,
                    audio_track_id: 7,
                })
                .is_empty()
        );

        state.confirm_loaded(12.0);
        assert_eq!(
            state.dispatch(Action::SetAudioVisualization {
                enabled: true,
                audio_track_id: 7,
            }),
            [Effect::Engine(vec![
                "set".into(),
                "lavfi-complex".into(),
                "[aid7] asplit [foxide-viz] [ao] ; [foxide-viz] showwaves=s=960x270:mode=cline:rate=24:colors=0x87e64b [vo]".into(),
            ])]
        );
        assert!(state.audio_visualization);
        assert_eq!(
            state.dispatch(Action::SetAudioVisualization {
                enabled: false,
                audio_track_id: 0,
            }),
            [Effect::Engine(vec![
                "set".into(),
                "lavfi-complex".into(),
                "".into()
            ])]
        );
        assert!(!state.audio_visualization);
    }

    #[test]
    fn navigating_to_another_item_clears_visualization_while_engine_switches_playlist_item() {
        let mut state = UiState {
            playlist: vec!["first.flac".into(), "second.flac".into()].into(),
            ..UiState::default()
        };
        state.confirm_loaded(12.0);
        state.dispatch(Action::SetAudioVisualization {
            enabled: true,
            audio_track_id: 1,
        });

        assert_eq!(state.dispatch(Action::Next), [Effect::PlayPlaylistIndex(1)]);
        assert!(!state.audio_visualization);
        assert!(state.loaded);
    }

    #[test]
    fn stopping_clears_visualization_state_without_engine_work() {
        let mut state = UiState::default();
        state.confirm_loaded(12.0);
        state.dispatch(Action::SetAudioVisualization {
            enabled: true,
            audio_track_id: 1,
        });

        assert_eq!(state.dispatch(Action::Stop), [Effect::Stop]);
        assert!(!state.audio_visualization);
        assert!(!state.loaded);
    }

    #[test]
    fn opening_a_new_queue_clears_visualization_state_without_engine_work() {
        let mut state = UiState::default();
        state.confirm_loaded(12.0);
        state.dispatch(Action::SetAudioVisualization {
            enabled: true,
            audio_track_id: 1,
        });

        assert_eq!(
            state.dispatch(Action::Open(vec!["replacement.flac".into()])),
            [Effect::LoadPlaylist(Arc::new(vec![
                "replacement.flac".into()
            ]))]
        );
        assert!(!state.audio_visualization);
        assert!(!state.loaded);
    }

    #[test]
    fn stereo_modes_emit_owned_filters_and_off_removes_only_owned_filter() {
        let mut state = UiState::default();
        state.confirm_loaded(10.0);
        for (mode, output) in [
            (1.0, "sbsl:out=arcd"),
            (2.0, "sbsl:out=abl"),
            (3.0, "sbsr:out=arcd"),
            (4.0, "sbsr:out=sbsl"),
            (5.0, "abl:out=arcd"),
            (6.0, "abl:out=sbsl"),
        ] {
            let effects = state
                .dispatch_video_control(VideoControl::from_ui_action("stereo-3d", mode).unwrap());
            assert!(matches!(&effects[..], [Effect::Engine(args)] if args[2].contains(output)));
        }
        assert_eq!(
            state.dispatch_video_control(VideoControl::from_ui_action("stereo-3d", 0.0).unwrap()),
            vec![Effect::Engine(vec![
                "vf".into(),
                "remove".into(),
                "@foxide-stereo3d".into()
            ])]
        );
    }

    #[test]
    fn panorama_presets_drag_and_off_are_bounded_and_owned() {
        let mut state = UiState::default();
        state.confirm_loaded(10.0);
        for (preset, expected) in [
            (1.0, "yaw=0:pitch=0"),
            (2.0, "yaw=-90:pitch=0"),
            (3.0, "yaw=90:pitch=0"),
            (4.0, "yaw=180:pitch=0"),
            (5.0, "yaw=0:pitch=45"),
            (6.0, "yaw=0:pitch=-45"),
        ] {
            let effects = state.dispatch_video_control(
                VideoControl::from_ui_action("panorama-360", preset).unwrap(),
            );
            assert!(matches!(&effects[..], [Effect::Engine(args)] if args[2].contains(expected)));
        }
        state.dispatch_video_control(VideoControl::from_ui_action("panorama-360", 1.0).unwrap());
        state
            .dispatch_video_control(VideoControl::from_ui_action("panorama-yaw", -12.125).unwrap());
        state
            .dispatch_video_control(VideoControl::from_ui_action("panorama-pitch", 120.0).unwrap());
        assert_eq!(state.video_control.panorama_angles, Some((-12.125, 89.0)));
        assert!(VideoControl::from_ui_action("panorama-yaw", 181.0).is_none());
        assert_eq!(
            state
                .dispatch_video_control(VideoControl::from_ui_action("panorama-360", 0.0).unwrap()),
            vec![Effect::Engine(vec![
                "vf".into(),
                "remove".into(),
                "@foxide-panorama360".into()
            ])]
        );
        assert!(
            state
                .dispatch_video_control(VideoControl::from_ui_action("panorama-yaw", 1.0).unwrap())
                .is_empty()
        );
    }

    #[test]
    fn resetting_video_control_state_clears_panorama_drag_state() {
        let mut state = UiState::default();
        state.confirm_loaded(10.0);
        state.dispatch_video_control(VideoControl::from_ui_action("panorama-360", 1.0).unwrap());

        state.reset_video_control_state();

        assert!(
            state
                .dispatch_video_control(VideoControl::from_ui_action("panorama-yaw", 5.0).unwrap())
                .is_empty()
        );
    }

    #[test]
    fn video_controls_reject_invalid_values_and_do_nothing_without_loaded_media() {
        for value in [-1.0, 0.5, 7.0, f64::NAN, f64::INFINITY] {
            assert!(VideoControl::from_ui_action("stereo-3d", value).is_none());
            assert!(VideoControl::from_ui_action("panorama-360", value).is_none());
        }
        let mut state = UiState::default();
        assert!(
            state
                .dispatch_video_control(VideoControl::Stereo3d(1))
                .is_empty()
        );
    }
    #[test]
    fn hd_audio_passthrough_is_explicit_and_requires_loaded_media() {
        let mut state = UiState::default();
        assert!(state.dispatch(Action::SetAudioPassthrough(true)).is_empty());
        state.confirm_loaded(30.0);
        assert_eq!(
            state.dispatch(Action::SetAudioPassthrough(true)),
            vec![
                Effect::Engine(vec![
                    "set".into(),
                    "audio-spdif".into(),
                    super::HD_AUDIO_PASSTHROUGH_CODECS.into()
                ]),
                Effect::Engine(vec!["set".into(), "audio-exclusive".into(), "yes".into()]),
            ]
        );
        assert!(
            !state.audio_passthrough,
            "the menu reflects engine-accepted state"
        );
        assert!(state.sync_audio_passthrough(super::HD_AUDIO_PASSTHROUGH_CODECS, "yes"));
        assert!(state.audio_passthrough);
        assert_eq!(
            state.dispatch(Action::SetAudioPassthrough(false)),
            vec![
                Effect::Engine(vec!["set".into(), "audio-spdif".into(), "no".into()]),
                Effect::Engine(vec!["set".into(), "audio-exclusive".into(), "no".into()]),
            ]
        );
        assert!(state.audio_passthrough);
        assert!(state.sync_audio_passthrough("no", "no"));
        assert!(!state.audio_passthrough);
    }

    #[test]
    fn passthrough_menu_waits_for_both_native_settings() {
        let mut state = UiState::default();
        state.confirm_loaded(30.0);
        state.dispatch(Action::SetAudioPassthrough(true));
        assert!(!state.audio_passthrough);
        assert!(!state.sync_audio_passthrough(super::HD_AUDIO_PASSTHROUGH_CODECS, "no"));
        assert!(!state.audio_passthrough);
        assert!(state.sync_audio_passthrough(super::HD_AUDIO_PASSTHROUGH_CODECS, "yes"));
        assert!(state.audio_passthrough);
    }

    #[test]
    fn system_media_play_and_pause_wait_for_engine_confirmation() {
        let mut state = UiState::default();
        state.confirm_loaded(42.0);
        state.paused = true;

        assert_eq!(
            state.dispatch(Action::SetPaused(false)),
            vec![Effect::Pause(false)]
        );
        assert!(state.paused);

        state.paused = false;
        assert_eq!(
            state.dispatch(Action::SetPaused(true)),
            vec![Effect::Pause(true)]
        );
        assert!(!state.paused);

        state.loaded = false;
        assert!(state.dispatch(Action::SetPaused(false)).is_empty());
    }

    #[test]
    fn opening_a_disc_folder_selects_the_device_and_loads_the_disc_protocol() {
        let cases = [
            (DiscKind::Dvd, "dvd-device", "dvd://"),
            (DiscKind::BluRay, "bluray-device", "bd://"),
        ];

        for (kind, option, protocol) in cases {
            let device = PathBuf::from("/media/Disc One");
            let mut state = UiState::default();
            state.confirm_loaded(120.0);

            let effects = state.open_disc(kind, device.clone());

            assert_eq!(state.playlist.as_ref(), &vec![device.clone()]);
            assert_eq!(state.selected, 0);
            assert!(!state.loaded);
            assert_eq!(
                effects,
                vec![
                    Effect::Engine(vec![
                        "set".into(),
                        option.into(),
                        device.to_string_lossy().into_owned(),
                    ]),
                    Effect::Engine(vec!["set".into(), "disc-menu".into(), "yes".into()]),
                    Effect::Engine(vec!["loadfile".into(), protocol.into(), "replace".into(),]),
                ]
            );
        }
    }

    #[test]
    fn disc_folder_validation_requires_the_matching_structure() {
        let root = std::env::temp_dir().join(format!(
            "foxide-disc-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let dvd = root.join("dvd");
        let bluray = root.join("bluray");
        std::fs::create_dir_all(dvd.join("VIDEO_TS")).unwrap();
        std::fs::write(dvd.join("VIDEO_TS/VIDEO_TS.IFO"), b"DVDVIDEO-VMG").unwrap();
        std::fs::create_dir_all(bluray.join("BDMV")).unwrap();
        std::fs::write(bluray.join("BDMV/index.bdmv"), b"INDX0200").unwrap();

        assert!(DiscKind::Dvd.validate_folder(&dvd).is_ok());
        assert!(DiscKind::BluRay.validate_folder(&bluray).is_ok());
        assert!(DiscKind::Dvd.validate_folder(&bluray).is_err());
        assert!(DiscKind::BluRay.validate_folder(&dvd).is_err());
        assert!(
            DiscKind::Dvd
                .validate_folder(&root.join("missing"))
                .is_err()
        );

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn disc_folder_validation_rejects_empty_structure_markers() {
        let root = std::env::temp_dir().join(format!(
            "foxide-disc-empty-markers-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let dvd = root.join("dvd/VIDEO_TS");
        let bluray = root.join("bluray/BDMV");
        std::fs::create_dir_all(&dvd).unwrap();
        std::fs::create_dir_all(&bluray).unwrap();
        std::fs::File::create(dvd.join("VIDEO_TS.IFO")).unwrap();
        std::fs::File::create(bluray.join("index.bdmv")).unwrap();

        assert!(DiscKind::Dvd.validate_folder(&root.join("dvd")).is_err());
        assert!(
            DiscKind::BluRay
                .validate_folder(&root.join("bluray"))
                .is_err()
        );

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn disc_folder_validation_rejects_truncated_bluray_index_headers() {
        let root = std::env::temp_dir().join(format!(
            "foxide-disc-truncated-index-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let bluray = root.join("bluray/BDMV");
        std::fs::create_dir_all(&bluray).unwrap();
        std::fs::write(bluray.join("index.bdmv"), b"INDX").unwrap();

        assert!(
            DiscKind::BluRay
                .validate_folder(&root.join("bluray"))
                .is_err()
        );

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn disc_iso_validation_requires_a_recognized_volume_descriptor() {
        use std::io::{Seek, SeekFrom, Write};

        let root = std::env::temp_dir().join(format!(
            "foxide-disc-iso-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();

        let iso9660 = root.join("dvd.ISO");
        let mut file = std::fs::File::create(&iso9660).unwrap();
        file.set_len(18 * 2_048).unwrap();
        file.seek(SeekFrom::Start(16 * 2_048)).unwrap();
        let mut primary = [0_u8; 2_048];
        primary[0] = 1;
        primary[1..6].copy_from_slice(b"CD001");
        primary[6] = 1;
        primary[80..84].copy_from_slice(&18_u32.to_le_bytes());
        primary[84..88].copy_from_slice(&18_u32.to_be_bytes());
        primary[128..130].copy_from_slice(&2_048_u16.to_le_bytes());
        primary[130..132].copy_from_slice(&2_048_u16.to_be_bytes());
        file.write_all(&primary).unwrap();
        file.seek(SeekFrom::Start(17 * 2_048)).unwrap();
        let mut terminator = [0_u8; 2_048];
        terminator[0] = 255;
        terminator[1..6].copy_from_slice(b"CD001");
        terminator[6] = 1;
        file.write_all(&terminator).unwrap();
        assert!(DiscKind::Dvd.validate_source(&iso9660).is_ok());

        let udf = root.join("bluray.iso");
        let mut file = std::fs::File::create(&udf).unwrap();
        file.set_len(273 * 2_048).unwrap();
        file.seek(SeekFrom::Start(256 * 2_048)).unwrap();
        let mut anchor = [0_u8; 512];
        anchor[0..2].copy_from_slice(&2_u16.to_le_bytes());
        anchor[2..4].copy_from_slice(&2_u16.to_le_bytes());
        anchor[10..12].copy_from_slice(&496_u16.to_le_bytes());
        anchor[12..16].copy_from_slice(&256_u32.to_le_bytes());
        anchor[16..20].copy_from_slice(&(16 * 2_048_u32).to_le_bytes());
        anchor[20..24].copy_from_slice(&257_u32.to_le_bytes());
        let anchor_crc = udf_descriptor_crc(&anchor[16..]);
        anchor[8..10].copy_from_slice(&anchor_crc.to_le_bytes());
        anchor[4] = anchor[..16]
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != 4)
            .fold(0_u8, |sum, (_, byte)| sum.wrapping_add(*byte));
        file.write_all(&anchor).unwrap();
        file.seek(SeekFrom::Start(257 * 2_048)).unwrap();
        for (identifier, location) in [(1, 257), (5, 258), (6, 259), (8, 260)] {
            file.write_all(&udf_test_descriptor(identifier, location))
                .unwrap();
        }
        assert!(DiscKind::BluRay.validate_source(&udf).is_ok());

        let malformed = root.join("broken.iso");
        std::fs::write(&malformed, b"not a disc image").unwrap();
        assert!(DiscKind::Dvd.validate_source(&malformed).is_err());
        assert!(
            DiscKind::Dvd
                .validate_source(&root.join("missing.iso"))
                .is_err()
        );

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn disc_iso_validation_rejects_an_invalid_primary_volume_block_size() {
        use std::io::{Seek, SeekFrom, Write};

        let path = std::env::temp_dir().join(format!(
            "foxide-disc-invalid-iso-block-size-{}-{}.iso",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut file = std::fs::File::create(&path).unwrap();
        file.set_len(18 * 2_048).unwrap();

        let mut primary = [0_u8; 2_048];
        primary[0] = 1;
        primary[1..6].copy_from_slice(b"CD001");
        primary[6] = 1;
        primary[80..84].copy_from_slice(&18_u32.to_le_bytes());
        primary[84..88].copy_from_slice(&18_u32.to_be_bytes());
        primary[128..130].copy_from_slice(&1_024_u16.to_le_bytes());
        primary[130..132].copy_from_slice(&1_024_u16.to_be_bytes());
        file.seek(SeekFrom::Start(16 * 2_048)).unwrap();
        file.write_all(&primary).unwrap();
        let mut terminator = [0_u8; 2_048];
        terminator[0] = 255;
        terminator[1..6].copy_from_slice(b"CD001");
        terminator[6] = 1;
        file.write_all(&terminator).unwrap();
        drop(file);

        assert!(DiscKind::Dvd.validate_source(&path).is_err());

        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn disc_iso_validation_rejects_a_truncated_udf_anchor() {
        use std::io::{Seek, SeekFrom, Write};

        let path = std::env::temp_dir().join(format!(
            "foxide-disc-truncated-udf-{}-{}.iso",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut file = std::fs::File::create(&path).unwrap();
        file.set_len(256 * 2_048 + 16).unwrap();
        file.seek(SeekFrom::Start(256 * 2_048)).unwrap();
        let mut truncated_anchor = [0_u8; 16];
        truncated_anchor[0..2].copy_from_slice(&2_u16.to_le_bytes());
        truncated_anchor[12..16].copy_from_slice(&256_u32.to_le_bytes());
        file.write_all(&truncated_anchor).unwrap();
        drop(file);

        assert!(DiscKind::BluRay.validate_source(&path).is_err());

        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn disc_iso_validation_rejects_a_udf_anchor_with_an_invalid_tag_checksum() {
        use std::io::{Seek, SeekFrom, Write};

        let path = std::env::temp_dir().join(format!(
            "foxide-disc-invalid-udf-checksum-{}-{}.iso",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut file = std::fs::File::create(&path).unwrap();
        file.set_len(258 * 2_048).unwrap();
        file.seek(SeekFrom::Start(256 * 2_048)).unwrap();
        let mut anchor = [0_u8; 512];
        anchor[0..2].copy_from_slice(&2_u16.to_le_bytes());
        anchor[2..4].copy_from_slice(&2_u16.to_le_bytes());
        anchor[12..16].copy_from_slice(&256_u32.to_le_bytes());
        anchor[16..20].copy_from_slice(&2_048_u32.to_le_bytes());
        anchor[20..24].copy_from_slice(&257_u32.to_le_bytes());
        file.write_all(&anchor).unwrap();
        drop(file);

        assert!(DiscKind::BluRay.validate_source(&path).is_err());

        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn disc_iso_validation_rejects_a_udf_anchor_with_an_invalid_descriptor_crc() {
        use std::io::{Seek, SeekFrom, Write};

        let path = std::env::temp_dir().join(format!(
            "foxide-disc-invalid-udf-crc-{}-{}.iso",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut file = std::fs::File::create(&path).unwrap();
        file.set_len(273 * 2_048).unwrap();
        file.seek(SeekFrom::Start(256 * 2_048)).unwrap();
        let mut anchor = [0_u8; 512];
        anchor[0..2].copy_from_slice(&2_u16.to_le_bytes());
        anchor[2..4].copy_from_slice(&2_u16.to_le_bytes());
        anchor[10..12].copy_from_slice(&496_u16.to_le_bytes());
        anchor[12..16].copy_from_slice(&256_u32.to_le_bytes());
        anchor[16..20].copy_from_slice(&(16 * 2_048_u32).to_le_bytes());
        anchor[20..24].copy_from_slice(&257_u32.to_le_bytes());
        let invalid_crc = udf_descriptor_crc(&anchor[16..]) ^ 1;
        anchor[8..10].copy_from_slice(&invalid_crc.to_le_bytes());
        anchor[4] = anchor[..16]
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != 4)
            .fold(0_u8, |sum, (_, byte)| sum.wrapping_add(*byte));
        file.write_all(&anchor).unwrap();
        file.seek(SeekFrom::Start(257 * 2_048)).unwrap();
        for (identifier, location) in [(1, 257), (5, 258), (6, 259)] {
            file.write_all(&udf_test_descriptor(identifier, location))
                .unwrap();
        }
        drop(file);

        assert!(DiscKind::BluRay.validate_source(&path).is_err());

        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn disc_iso_validation_rejects_a_udf_volume_descriptor_with_an_invalid_crc() {
        use std::io::{Seek, SeekFrom, Write};

        let path = std::env::temp_dir().join(format!(
            "foxide-disc-invalid-vds-crc-{}-{}.iso",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut file = std::fs::File::create(&path).unwrap();
        file.set_len(273 * 2_048).unwrap();
        file.seek(SeekFrom::Start(256 * 2_048)).unwrap();
        let mut anchor = [0_u8; 512];
        anchor[0..2].copy_from_slice(&2_u16.to_le_bytes());
        anchor[2..4].copy_from_slice(&2_u16.to_le_bytes());
        anchor[10..12].copy_from_slice(&496_u16.to_le_bytes());
        anchor[12..16].copy_from_slice(&256_u32.to_le_bytes());
        anchor[16..20].copy_from_slice(&(16 * 2_048_u32).to_le_bytes());
        anchor[20..24].copy_from_slice(&257_u32.to_le_bytes());
        let crc = udf_descriptor_crc(&anchor[16..]);
        anchor[8..10].copy_from_slice(&crc.to_le_bytes());
        anchor[4] = anchor[..16]
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != 4)
            .fold(0_u8, |sum, (_, byte)| sum.wrapping_add(*byte));
        file.write_all(&anchor).unwrap();
        file.seek(SeekFrom::Start(257 * 2_048)).unwrap();
        for (identifier, location) in [(1, 257), (5, 258), (6, 259), (8, 260)] {
            let mut descriptor = udf_test_descriptor(identifier, location);
            if identifier == 6 {
                descriptor[16] ^= 1;
            }
            file.write_all(&descriptor).unwrap();
        }
        drop(file);

        assert!(DiscKind::BluRay.validate_source(&path).is_err());

        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn disc_iso_validation_rejects_a_udf_extent_without_a_terminating_sequence() {
        use std::io::{Seek, SeekFrom, Write};

        let path = std::env::temp_dir().join(format!(
            "foxide-disc-udf-missing-terminator-{}-{}.iso",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut file = std::fs::File::create(&path).unwrap();
        file.set_len(273 * 2_048).unwrap();
        file.seek(SeekFrom::Start(256 * 2_048)).unwrap();
        let mut anchor = [0_u8; 512];
        anchor[0..2].copy_from_slice(&2_u16.to_le_bytes());
        anchor[2..4].copy_from_slice(&2_u16.to_le_bytes());
        anchor[10..12].copy_from_slice(&496_u16.to_le_bytes());
        anchor[12..16].copy_from_slice(&256_u32.to_le_bytes());
        anchor[16..20].copy_from_slice(&(16 * 2_048_u32).to_le_bytes());
        anchor[20..24].copy_from_slice(&257_u32.to_le_bytes());
        let crc = udf_descriptor_crc(&anchor[16..]);
        anchor[8..10].copy_from_slice(&crc.to_le_bytes());
        anchor[4] = anchor[..16]
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != 4)
            .fold(0_u8, |sum, (_, byte)| sum.wrapping_add(*byte));
        file.write_all(&anchor).unwrap();
        file.seek(SeekFrom::Start(257 * 2_048)).unwrap();
        for (identifier, location) in [(1, 257), (5, 258), (6, 259)] {
            file.write_all(&udf_test_descriptor(identifier, location))
                .unwrap();
        }
        drop(file);

        assert!(DiscKind::BluRay.validate_source(&path).is_err());

        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn disc_iso_validation_rejects_a_udf_sequence_extent_shorter_than_16_sectors() {
        use std::io::{Seek, SeekFrom, Write};

        let path = std::env::temp_dir().join(format!(
            "foxide-disc-short-udf-extent-{}-{}.iso",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut file = std::fs::File::create(&path).unwrap();
        file.set_len(273 * 2_048).unwrap();
        file.seek(SeekFrom::Start(256 * 2_048)).unwrap();
        let mut anchor = [0_u8; 512];
        anchor[0..2].copy_from_slice(&2_u16.to_le_bytes());
        anchor[2..4].copy_from_slice(&2_u16.to_le_bytes());
        anchor[10..12].copy_from_slice(&496_u16.to_le_bytes());
        anchor[12..16].copy_from_slice(&256_u32.to_le_bytes());
        anchor[16..20].copy_from_slice(&(4 * 2_048_u32).to_le_bytes());
        anchor[20..24].copy_from_slice(&257_u32.to_le_bytes());
        let crc = udf_descriptor_crc(&anchor[16..]);
        anchor[8..10].copy_from_slice(&crc.to_le_bytes());
        anchor[4] = anchor[..16]
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != 4)
            .fold(0_u8, |sum, (_, byte)| sum.wrapping_add(*byte));
        file.write_all(&anchor).unwrap();
        file.seek(SeekFrom::Start(257 * 2_048)).unwrap();
        for (identifier, location) in [(1, 257), (5, 258), (6, 259), (8, 260)] {
            file.write_all(&udf_test_descriptor(identifier, location))
                .unwrap();
        }
        drop(file);

        assert!(DiscKind::BluRay.validate_source(&path).is_err());

        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn disc_iso_validation_rejects_reserved_high_bits_in_udf_extent_length() {
        use std::io::{Seek, SeekFrom, Write};

        let path = std::env::temp_dir().join(format!(
            "foxide-disc-udf-extent-reserved-bits-{}-{}.iso",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut file = std::fs::File::create(&path).unwrap();
        file.set_len(273 * 2_048).unwrap();
        file.seek(SeekFrom::Start(256 * 2_048)).unwrap();
        let mut anchor = [0_u8; 512];
        anchor[0..2].copy_from_slice(&2_u16.to_le_bytes());
        anchor[2..4].copy_from_slice(&2_u16.to_le_bytes());
        anchor[10..12].copy_from_slice(&496_u16.to_le_bytes());
        anchor[12..16].copy_from_slice(&256_u32.to_le_bytes());
        anchor[16..20].copy_from_slice(&((1_u32 << 30) | (16 * 2_048)).to_le_bytes());
        anchor[20..24].copy_from_slice(&257_u32.to_le_bytes());
        let crc = udf_descriptor_crc(&anchor[16..]);
        anchor[8..10].copy_from_slice(&crc.to_le_bytes());
        anchor[4] = anchor[..16]
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != 4)
            .fold(0_u8, |sum, (_, byte)| sum.wrapping_add(*byte));
        file.write_all(&anchor).unwrap();
        file.seek(SeekFrom::Start(257 * 2_048)).unwrap();
        for (identifier, location) in [(1, 257), (5, 258), (6, 259), (8, 260)] {
            file.write_all(&udf_test_descriptor(identifier, location))
                .unwrap();
        }
        drop(file);

        assert!(DiscKind::BluRay.validate_source(&path).is_err());

        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn disc_iso_validation_accepts_a_large_udf_extent_with_an_early_terminator() {
        use std::io::{Seek, SeekFrom, Write};

        let path = std::env::temp_dir().join(format!(
            "foxide-disc-large-udf-extent-{}-{}.iso",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut file = std::fs::File::create(&path).unwrap();
        file.set_len(514 * 2_048).unwrap();
        file.seek(SeekFrom::Start(256 * 2_048)).unwrap();
        let mut anchor = [0_u8; 512];
        anchor[0..2].copy_from_slice(&2_u16.to_le_bytes());
        anchor[2..4].copy_from_slice(&2_u16.to_le_bytes());
        anchor[10..12].copy_from_slice(&496_u16.to_le_bytes());
        anchor[12..16].copy_from_slice(&256_u32.to_le_bytes());
        anchor[16..20].copy_from_slice(&(257 * 2_048_u32).to_le_bytes());
        anchor[20..24].copy_from_slice(&257_u32.to_le_bytes());
        let crc = udf_descriptor_crc(&anchor[16..]);
        anchor[8..10].copy_from_slice(&crc.to_le_bytes());
        anchor[4] = anchor[..16]
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != 4)
            .fold(0_u8, |sum, (_, byte)| sum.wrapping_add(*byte));
        file.write_all(&anchor).unwrap();
        file.seek(SeekFrom::Start(257 * 2_048)).unwrap();
        for (identifier, location) in [(1, 257), (5, 258), (6, 259), (8, 260)] {
            file.write_all(&udf_test_descriptor(identifier, location))
                .unwrap();
        }
        drop(file);

        assert!(DiscKind::BluRay.validate_source(&path).is_ok());

        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn disc_iso_validation_rejects_a_udf_extent_outside_the_image() {
        use std::io::{Seek, SeekFrom, Write};

        let path = std::env::temp_dir().join(format!(
            "foxide-disc-out-of-bounds-udf-{}-{}.iso",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut file = std::fs::File::create(&path).unwrap();
        file.set_len(258 * 2_048).unwrap();
        file.seek(SeekFrom::Start(256 * 2_048)).unwrap();
        let mut anchor = [0_u8; 512];
        anchor[0..2].copy_from_slice(&2_u16.to_le_bytes());
        anchor[2..4].copy_from_slice(&2_u16.to_le_bytes());
        anchor[12..16].copy_from_slice(&256_u32.to_le_bytes());
        anchor[16..20].copy_from_slice(&(16 * 2_048_u32).to_le_bytes());
        anchor[20..24].copy_from_slice(&258_u32.to_le_bytes());
        anchor[4] = anchor[..16]
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != 4)
            .fold(0_u8, |sum, (_, byte)| sum.wrapping_add(*byte));
        file.write_all(&anchor).unwrap();
        drop(file);

        assert!(DiscKind::BluRay.validate_source(&path).is_err());

        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn udf_descriptor_crc_matches_the_ecma_167_reference_vector() {
        assert_eq!(udf_descriptor_crc(&[0x70, 0x6a, 0x77]), 0x3299);
    }

    #[test]
    fn disc_iso_validation_rejects_a_truncated_iso9660_descriptor() {
        use std::io::{Seek, SeekFrom, Write};

        let path = std::env::temp_dir().join(format!(
            "foxide-disc-truncated-iso-{}-{}.iso",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut file = std::fs::File::create(&path).unwrap();
        file.set_len(16 * 2_048 + 7).unwrap();
        file.seek(SeekFrom::Start(16 * 2_048)).unwrap();
        file.write_all(&[1, b'C', b'D', b'0', b'0', b'1', 1])
            .unwrap();
        drop(file);

        assert!(DiscKind::Dvd.validate_source(&path).is_err());

        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn disc_iso_validation_rejects_an_unterminated_iso9660_descriptor_set() {
        use std::io::{Seek, SeekFrom, Write};

        let path = std::env::temp_dir().join(format!(
            "foxide-disc-unterminated-iso-{}-{}.iso",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut file = std::fs::File::create(&path).unwrap();
        file.set_len(17 * 2_048).unwrap();
        file.seek(SeekFrom::Start(16 * 2_048)).unwrap();
        file.write_all(&[1, b'C', b'D', b'0', b'0', b'1', 1])
            .unwrap();
        drop(file);

        assert!(DiscKind::Dvd.validate_source(&path).is_err());

        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn disc_navigation_controls_map_only_to_supported_discnav_commands() {
        let cases = [
            (DiscNavigationAction::Menu, "menu", "disc-menu"),
            (DiscNavigationAction::Popup, "popup", "disc-popup"),
            (DiscNavigationAction::Up, "up", "disc-up"),
            (DiscNavigationAction::Down, "down", "disc-down"),
            (DiscNavigationAction::Left, "left", "disc-left"),
            (DiscNavigationAction::Right, "right", "disc-right"),
            (DiscNavigationAction::Select, "select", "disc-select"),
            (DiscNavigationAction::Previous, "prev", "disc-back"),
        ];

        let mut state = UiState::default();
        for (action, command, ui_name) in cases {
            assert_eq!(DiscNavigationAction::from_ui_action(ui_name), Some(action));
            state.confirm_loaded(120.0);
            assert_eq!(
                state.disc_navigation(action),
                vec![Effect::Engine(vec!["discnav".into(), command.into()])]
            );
        }
        state.loaded = false;
        assert!(state.disc_navigation(DiscNavigationAction::Menu).is_empty());
        assert_eq!(DiscNavigationAction::from_ui_action("disc-exec"), None);
    }
}
