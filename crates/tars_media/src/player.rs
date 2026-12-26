//! Plays video and sound with Windows.
//!
//! Windows decodes the video and gives each frame as a picture. The window
//! draws it like any other picture, so it scrolls and clips like one.

use std::{path::Path, time::Duration};

use crate::{Picture, Result};

/// What a player is doing now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerState {
    pub is_ready: bool,
    pub is_playing: bool,
    pub position: Duration,
    pub length: Duration,
    /// From 0 to 1.
    pub volume: f64,
    pub is_muted: bool,
    pub speed: f64,
    pub has_failed: bool,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            is_ready: false,
            is_playing: false,
            position: Duration::ZERO,
            length: Duration::ZERO,
            volume: 1.,
            is_muted: false,
            speed: 1.,
            has_failed: false,
        }
    }
}

#[cfg(windows)]
pub use native::Player;

#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "reading a video frame needs Direct3D, which has no safe bindings"
)]
mod native {
    use std::sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    };

    use windows::{
        Foundation::{TimeSpan, TypedEventHandler},
        Graphics::DirectX::Direct3D11::IDirect3DSurface,
        Media::{
            Core::MediaSource,
            Playback::{MediaPlaybackState, MediaPlayer},
        },
        Storage::{FileAccessMode, Streams::FileRandomAccessStream},
        Win32::{
            Graphics::{
                Direct3D::D3D_DRIVER_TYPE_HARDWARE,
                Direct3D11::{
                    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_CPU_ACCESS_READ,
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                    D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION,
                    D3D11_TEXTURE2D_DESC, D3D11_USAGE, D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING,
                    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread,
                    ID3D11Texture2D,
                },
                Dxgi::{
                    Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
                    IDXGISurface,
                },
            },
            System::WinRT::Direct3D11::CreateDirect3D11SurfaceFromDXGISurface,
        },
        core::{Error, HSTRING, Interface as _, Ref},
    };

    use super::{Duration, Path, Picture, PlayerState, Result};

    /// Larger frames would take too long to copy.
    const WIDEST: u32 = 1920;

    /// Where Windows puts frames, and where they are read from.
    struct Screen {
        width: u32,
        height: u32,
        context: ID3D11DeviceContext,
        surface: IDirect3DSurface,
        target: ID3D11Texture2D,
        readable: ID3D11Texture2D,
    }

    // SAFETY: The device is made safe to use from several threads in `new`, and
    // the mutex in `Shared` lets only one thread use the context at a time.
    unsafe impl Send for Screen {}

    impl Screen {
        fn new(width: u32, height: u32) -> windows::core::Result<Self> {
            let (mut device, mut context) = (None, None);
            // SAFETY: Both results are valid places to write to.
            unsafe {
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_HARDWARE,
                    windows::Win32::Foundation::HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                )?;
            }
            let device: ID3D11Device = device.ok_or_else(Error::empty)?;
            let context: ID3D11DeviceContext = context.ok_or_else(Error::empty)?;
            // SAFETY: The context is valid. The old setting is not needed.
            unsafe {
                let _ = context
                    .cast::<ID3D11Multithread>()?
                    .SetMultithreadProtected(true);
            }
            let texture = |usage: D3D11_USAGE, bind: i32, read: i32| {
                let shape = D3D11_TEXTURE2D_DESC {
                    Width: width,
                    Height: height,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: usage,
                    BindFlags: bind.cast_unsigned(),
                    CPUAccessFlags: read.cast_unsigned(),
                    MiscFlags: 0,
                };
                let mut texture: Option<ID3D11Texture2D> = None;
                // SAFETY: `shape` and the result outlive the call.
                unsafe { device.CreateTexture2D(&shape, None, Some(&mut texture))? };
                texture.ok_or_else(Error::empty)
            };
            let target = texture(
                D3D11_USAGE_DEFAULT,
                D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0,
                0,
            )?;
            let readable = texture(D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0)?;
            // SAFETY: The texture is a valid surface.
            let surface =
                unsafe { CreateDirect3D11SurfaceFromDXGISurface(&target.cast::<IDXGISurface>()?)? };
            Ok(Self {
                width,
                height,
                context,
                surface: surface.cast()?,
                target,
                readable,
            })
        }

        fn read(&self, player: &MediaPlayer) -> windows::core::Result<Picture> {
            player.CopyFrameToVideoSurface(&self.surface)?;
            let row = self.width as usize * 4;
            let mut pixels = Vec::with_capacity(row * self.height as usize);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            // SAFETY: Both textures have the same shape. While mapped, `pData`
            // points to `height` rows of `RowPitch` bytes, each at least `row`
            // long, and nothing else uses the context.
            unsafe {
                self.context.CopyResource(&self.readable, &self.target);
                self.context
                    .Map(&self.readable, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
                for index in 0..self.height as usize {
                    let start = map
                        .pData
                        .cast::<u8>()
                        .cast_const()
                        .add(index * map.RowPitch as usize);
                    pixels.extend_from_slice(std::slice::from_raw_parts(start, row));
                }
                self.context.Unmap(&self.readable, 0);
            }
            // Video has no alpha, and Windows leaves it empty for some formats.
            for pixel in pixels.as_chunks_mut::<4>().0 {
                pixel[3] = 255;
            }
            Ok(Picture {
                width: self.width,
                height: self.height,
                pixels,
            })
        }
    }

    #[derive(Default)]
    struct Shared {
        screen: Mutex<Option<Screen>>,
        frame: Mutex<Option<Picture>>,
        has_failed: AtomicBool,
    }

    fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(PoisonError::into_inner)
    }

    impl Shared {
        fn take_in_frame(&self, player: &MediaPlayer) -> windows::core::Result<()> {
            let session = player.PlaybackSession()?;
            let (width, height) = (session.NaturalVideoWidth()?, session.NaturalVideoHeight()?);
            if width == 0 || height == 0 {
                return Ok(());
            }
            let (width, height) = if width > WIDEST {
                (WIDEST, (height * WIDEST / width).max(1))
            } else {
                (width, height)
            };
            let mut screen = lock(&self.screen);
            let fits = screen
                .as_ref()
                .is_some_and(|screen| (screen.width, screen.height) == (width, height));
            if !fits {
                *screen = Some(Screen::new(width, height)?);
            }
            if let Some(screen) = &*screen {
                let picture = screen.read(player)?;
                *lock(&self.frame) = Some(picture);
            }
            Ok(())
        }
    }

    /// A video or sound that is open. It stops when dropped.
    pub struct Player {
        player: MediaPlayer,
        shared: Arc<Shared>,
    }

    impl Player {
        /// Opens a file. `kind` is its media type, such as `video/mp4`, as
        /// attachments have no extension. `changed` is called from another
        /// thread for each new frame and state. Blocks for a moment.
        pub fn open(
            path: &Path,
            kind: &str,
            changed: impl Fn() + Send + Sync + 'static,
        ) -> Result<Self> {
            // Windows only opens full paths, and only with backslashes.
            let path = std::path::absolute(path)?;
            let stream = FileRandomAccessStream::OpenAsync(
                &HSTRING::from(path.as_os_str()),
                FileAccessMode::Read,
            )?
            .join()?;
            let player = MediaPlayer::new()?;
            player.SetAutoPlay(false)?;
            // Other media keys and overlays should not control a note.
            player.CommandManager()?.SetIsEnabled(false)?;
            player.SetIsVideoFrameServerEnabled(true)?;
            let shared = Arc::new(Shared::default());
            let changed = Arc::new(changed);
            player.VideoFrameAvailable(&TypedEventHandler::new({
                let (shared, changed) = (shared.clone(), changed.clone());
                move |player: Ref<MediaPlayer>, _| {
                    let taken = shared.take_in_frame(player.ok()?);
                    if let Err(error) = &taken
                        && !shared.has_failed.swap(true, Ordering::Relaxed)
                    {
                        tracing::error!("could not show a video: {error}");
                    }
                    changed();
                    taken
                }
            }))?;
            player.MediaFailed(&TypedEventHandler::new({
                let (shared, changed) = (shared.clone(), changed.clone());
                move |_, _| {
                    shared.has_failed.store(true, Ordering::Relaxed);
                    changed();
                    Ok(())
                }
            }))?;
            player.MediaOpened(&TypedEventHandler::new({
                let changed = changed.clone();
                move |_, _| {
                    changed();
                    Ok(())
                }
            }))?;
            player
                .PlaybackSession()?
                .PlaybackStateChanged(&TypedEventHandler::new(move |_, _| {
                    changed();
                    Ok(())
                }))?;
            let source = MediaSource::CreateFromStream(&stream, &HSTRING::from(kind))?;
            player.SetSource(&source)?;
            Ok(Self { player, shared })
        }

        pub fn state(&self) -> PlayerState {
            let read = || -> windows::core::Result<PlayerState> {
                let session = self.player.PlaybackSession()?;
                let state = session.PlaybackState()?;
                let time = |span: TimeSpan| {
                    Duration::from_nanos(u64::try_from(span.Duration).unwrap_or(0) * 100)
                };
                Ok(PlayerState {
                    is_ready: !matches!(
                        state,
                        MediaPlaybackState::None | MediaPlaybackState::Opening
                    ),
                    is_playing: matches!(
                        state,
                        MediaPlaybackState::Playing | MediaPlaybackState::Buffering
                    ),
                    position: time(session.Position()?),
                    length: time(session.NaturalDuration()?),
                    volume: self.player.Volume()?,
                    is_muted: self.player.IsMuted()?,
                    speed: session.PlaybackRate()?,
                    has_failed: self.shared.has_failed.load(Ordering::Relaxed),
                })
            };
            read().unwrap_or(PlayerState {
                has_failed: true,
                ..PlayerState::default()
            })
        }

        /// The newest frame, if there is one that was not taken yet.
        pub fn take_frame(&self) -> Option<Picture> {
            lock(&self.shared.frame).take()
        }

        pub fn play(&self) -> Result<()> {
            let state = self.state();
            // Playing again after the end starts over.
            if state.length > Duration::ZERO && state.position >= state.length {
                self.seek(Duration::ZERO)?;
            }
            Ok(self.player.Play()?)
        }

        pub fn pause(&self) -> Result<()> {
            Ok(self.player.Pause()?)
        }

        pub fn seek(&self, to: Duration) -> Result<()> {
            let span = TimeSpan {
                Duration: i64::try_from(to.as_nanos() / 100).unwrap_or(i64::MAX),
            };
            Ok(self.player.PlaybackSession()?.SetPosition(span)?)
        }

        /// From 0 to 1.
        pub fn set_volume(&self, volume: f64) -> Result<()> {
            Ok(self.player.SetVolume(volume.clamp(0., 1.))?)
        }

        pub fn set_muted(&self, muted: bool) -> Result<()> {
            Ok(self.player.SetIsMuted(muted)?)
        }

        pub fn set_speed(&self, speed: f64) -> Result<()> {
            Ok(self.player.PlaybackSession()?.SetPlaybackRate(speed)?)
        }
    }

    impl Drop for Player {
        fn drop(&mut self) {
            if let Err(error) = self.player.Close() {
                tracing::warn!("could not close a player: {error}");
            }
        }
    }
}

#[cfg(not(windows))]
pub use other::Player;

#[cfg(not(windows))]
mod other {
    use super::{Duration, Path, Picture, PlayerState, Result};
    use crate::MediaError;

    /// Video and sound only work on Windows for now, so this never opens.
    pub enum Player {}

    impl Player {
        pub fn open(
            _path: &Path,
            _kind: &str,
            _changed: impl Fn() + Send + Sync + 'static,
        ) -> Result<Self> {
            Err(MediaError::NotSupported)
        }

        pub fn state(&self) -> PlayerState {
            match *self {}
        }

        pub fn take_frame(&self) -> Option<Picture> {
            match *self {}
        }

        pub fn play(&self) -> Result<()> {
            match *self {}
        }

        pub fn pause(&self) -> Result<()> {
            match *self {}
        }

        pub fn seek(&self, _to: Duration) -> Result<()> {
            match *self {}
        }

        pub fn set_volume(&self, _volume: f64) -> Result<()> {
            match *self {}
        }

        pub fn set_muted(&self, _muted: bool) -> Result<()> {
            match *self {}
        }

        pub fn set_speed(&self, _speed: f64) -> Result<()> {
            match *self {}
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use std::time::Instant;

    use super::*;

    /// A quiet tone of one second.
    fn tone() -> Vec<u8> {
        const RATE: u32 = 8000;
        let samples = (0..RATE).flat_map(|at| {
            let wave = (f64::from(at) * 440. * std::f64::consts::TAU / f64::from(RATE)).sin();
            ((wave * 300.) as i16).to_le_bytes()
        });
        let data: Vec<u8> = samples.collect();
        let mut file = b"RIFF".to_vec();
        file.extend((36 + data.len() as u32).to_le_bytes());
        file.extend(b"WAVEfmt ");
        file.extend(16_u32.to_le_bytes());
        for short in [1_u16, 1] {
            file.extend(short.to_le_bytes());
        }
        file.extend(RATE.to_le_bytes());
        file.extend((RATE * 2).to_le_bytes());
        for short in [2_u16, 16] {
            file.extend(short.to_le_bytes());
        }
        file.extend(b"data");
        file.extend((data.len() as u32).to_le_bytes());
        file.extend(data);
        file
    }

    #[test]
    fn sound_opens_plays_and_stops() {
        let path = std::env::temp_dir().join(format!("tars-tone-{}", std::process::id()));
        std::fs::write(&path, tone()).unwrap();
        let (tell, changed) = std::sync::mpsc::channel();
        // The data folder can be given with either kind of slash.
        let path = std::path::PathBuf::from(path.to_string_lossy().replace('\\', "/"));
        let player = Player::open(&path, "audio/wav", move || {
            let _ = tell.send(());
        })
        .unwrap();
        player.set_muted(true).unwrap();
        let wait = |done: &dyn Fn(PlayerState) -> bool| {
            let start = Instant::now();
            while !done(player.state()) {
                assert!(start.elapsed() < Duration::from_secs(10), "took too long");
                let _ = changed.recv_timeout(Duration::from_millis(50));
            }
        };
        wait(&|state| state.is_ready);
        assert_eq!(player.state().length.as_secs(), 1);
        player.play().unwrap();
        wait(&|state| state.position > Duration::from_millis(100));
        player.pause().unwrap();
        wait(&|state| !state.is_playing);
        assert!(player.state().is_muted && !player.state().has_failed);
        drop(player);
        std::fs::remove_file(&path).unwrap();
    }
}
