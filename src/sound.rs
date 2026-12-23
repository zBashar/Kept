//! The sound of a video as an M4A file. Done by Media Foundation, the part of Windows that plays videos,
//! which is only loaded when this is used.

use crate::base::*;
use windows::Win32::Foundation::*;
use windows::Win32::Media::MediaFoundation::{
    IMFMediaType, IMFSinkWriter, IMFSourceReader, MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT, MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND,
    MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_FIRST_AUDIO_STREAM, MF_SOURCE_READERF_ENDOFSTREAM, MF_VERSION, MFAudioFormat_AAC, MFAudioFormat_PCM, MFMediaType_Audio,
    MFSTARTUP_LITE,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::core::*;
use std::ffi::c_void;

/// The few doors into Media Foundation that are needed, found when first used: asking for them
/// in the usual way would load all of it every time Kept starts.
struct Doors {
    startup: unsafe extern "system" fn(u32, u32) -> HRESULT,
    shutdown: unsafe extern "system" fn() -> HRESULT,
    media_type: unsafe extern "system" fn(*mut *mut c_void) -> HRESULT,
    reader: unsafe extern "system" fn(PCWSTR, *mut c_void, *mut *mut c_void) -> HRESULT,
    writer: unsafe extern "system" fn(PCWSTR, *mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
}

fn doors() -> Result<&'static Doors> {
    static DOORS: std::sync::OnceLock<Option<Doors>> = std::sync::OnceLock::new();
    DOORS
        .get_or_init(|| unsafe {
            let (base, files) = (LoadLibraryW(w!("mfplat.dll")).ok()?, LoadLibraryW(w!("mfreadwrite.dll")).ok()?);
            Some(Doors {
                startup: std::mem::transmute(GetProcAddress(base, s!("MFStartup"))?),
                shutdown: std::mem::transmute(GetProcAddress(base, s!("MFShutdown"))?),
                media_type: std::mem::transmute(GetProcAddress(base, s!("MFCreateMediaType"))?),
                reader: std::mem::transmute(GetProcAddress(files, s!("MFCreateSourceReaderFromURL"))?),
                writer: std::mem::transmute(GetProcAddress(files, s!("MFCreateSinkWriterFromURL"))?),
            })
        })
        .as_ref()
        .ok_or_else(|| ERROR_NOT_SUPPORTED.into())
}

#[allow(non_snake_case)]
unsafe fn MFCreateMediaType() -> Result<IMFMediaType> {
    unsafe {
        let mut out = std::ptr::null_mut();
        (doors()?.media_type)(&mut out).ok()?;
        Ok(IMFMediaType::from_raw(out))
    }
}

/// What Windows can usually read the sound of.
pub const KINDS: [&str; 12] = [".mp4", ".mov", ".m4v", ".mkv", ".avi", ".wmv", ".webm", ".3gp", ".wav", ".wma", ".mp3", ".flac"];

/// Writes the sound of `from` into the new file `to`. `going` is asked now and then whether to go on.
/// When it stops or fails, nothing stays behind.
pub fn save(from: &str, to: &str, going: impl Fn() -> bool) -> Result<()> {
    if exists(to) {
        return Err(ERROR_FILE_EXISTS.into());
    }
    unsafe {
        let doors = doors()?;
        (doors.startup)(MF_VERSION, MFSTARTUP_LITE).ok()?;
        let done = work(from, to, &going);
        _ = (doors.shutdown)();
        if done.is_err() {
            _ = std::fs::remove_file(long(to).to_string_lossy());
        }
        done
    }
}

unsafe fn work(from: &str, to: &str, going: &dyn Fn() -> bool) -> Result<()> {
    unsafe {
        let doors = doors()?;
        let mut out = std::ptr::null_mut();
        (doors.reader)(PCWSTR(h(from).as_ptr()), std::ptr::null_mut(), &mut out).ok()?;
        let reader = IMFSourceReader::from_raw(out);
        let audio = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        reader.SetStreamSelection(audio, true)?; // fails when there is no sound in it
        let native = reader.GetNativeMediaType(audio, 0)?;
        let mut out = std::ptr::null_mut();
        (doors.writer)(PCWSTR(h(to).as_ptr()), std::ptr::null_mut(), std::ptr::null_mut(), &mut out).ok()?;
        let writer = IMFSinkWriter::from_raw(out);
        let stream;
        if native.GetGUID(&MF_MT_SUBTYPE)? == MFAudioFormat_AAC {
            // It is the kind an M4A holds already: moved over as it is, so nothing of the quality is lost.
            let now = reader.GetCurrentMediaType(audio)?;
            stream = writer.AddStream(&now)?;
            writer.SetInputMediaType(stream, &now, None)?;
        } else {
            let rate = match native.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND).unwrap_or(48000) {
                44100 => 44100,
                _ => 48000,
            };
            let channels = native.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).unwrap_or(2).clamp(1, 2);
            let plain = MFCreateMediaType()?;
            plain.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            plain.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
            plain.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            plain.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate)?;
            plain.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, channels)?;
            plain.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, channels * 2)?;
            plain.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, rate * channels * 2)?;
            reader.SetCurrentMediaType(audio, None, &plain)?;
            let packed = MFCreateMediaType()?;
            packed.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            packed.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
            packed.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            packed.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate)?;
            packed.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, channels)?;
            packed.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 24000)?; // 192 kbit a second, the best this encoder does
            stream = writer.AddStream(&packed)?;
            writer.SetInputMediaType(stream, &reader.GetCurrentMediaType(audio)?, None)?;
        }
        writer.BeginWriting()?;
        loop {
            let (mut flags, mut sample) = (0u32, None);
            reader.ReadSample(audio, 0, None, Some(&mut flags), None, Some(&mut sample))?;
            if let Some(sample) = &sample {
                writer.WriteSample(stream, sample)?;
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                break;
            }
            if !going() {
                return Err(ERROR_CANCELLED.into());
            }
        }
        writer.Finalize()
    }
}

/// How loud a file is over its length: twenty values for each second, each from 0 to 1, handed to `each` as they
/// are found. `going` is asked now and then whether to go on.
pub fn loudness(from: &str, each: impl Fn(f32), going: impl Fn() -> bool) -> Result<()> {
    unsafe {
        let doors = doors()?;
        (doors.startup)(MF_VERSION, MFSTARTUP_LITE).ok()?;
        let done = listen(from, &each, &going);
        _ = (doors.shutdown)();
        done
    }
}

unsafe fn listen(from: &str, each: &dyn Fn(f32), going: &dyn Fn() -> bool) -> Result<()> {
    unsafe {
        let doors = doors()?;
        let mut out = std::ptr::null_mut();
        (doors.reader)(PCWSTR(h(from).as_ptr()), std::ptr::null_mut(), &mut out).ok()?;
        let reader = IMFSourceReader::from_raw(out);
        let audio = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        reader.SetStreamSelection(audio, true)?;
        let native = reader.GetNativeMediaType(audio, 0)?;
        let rate = native.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND).unwrap_or(48000).clamp(8000, 192000);
        let channels = native.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).unwrap_or(2).clamp(1, 2);
        let plain = MFCreateMediaType()?;
        plain.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        plain.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
        plain.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        plain.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate)?;
        plain.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, channels)?;
        plain.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, channels * 2)?;
        plain.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, rate * channels * 2)?;
        reader.SetCurrentMediaType(audio, None, &plain)?;
        let part = (rate * channels / 20) as usize; // values in a twentieth of a second
        let (mut seen, mut peak) = (0usize, 0i32);
        loop {
            let (mut flags, mut sample) = (0u32, None);
            reader.ReadSample(audio, 0, None, Some(&mut flags), None, Some(&mut sample))?;
            if let Some(sample) = &sample {
                let buffer = sample.ConvertToContiguousBuffer()?;
                let (mut data, mut length) = (std::ptr::null_mut(), 0u32);
                buffer.Lock(&mut data, None, Some(&mut length))?;
                let values = std::slice::from_raw_parts(data as *const i16, length as usize / 2);
                for v in values {
                    peak = peak.max((*v as i32).abs());
                    seen += 1;
                    if seen == part {
                        each(peak as f32 / 32768.);
                        (seen, peak) = (0, 0);
                    }
                }
                buffer.Unlock()?;
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                return Ok(());
            }
            if !going() {
                return Err(ERROR_CANCELLED.into());
            }
        }
    }
}
