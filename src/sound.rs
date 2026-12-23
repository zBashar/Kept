//! The sound of a video as an M4A file. Done by Media Foundation, the part of Windows that plays videos,
//! which is only loaded when this is used.

use crate::base::*;
use windows::Win32::Foundation::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::core::*;

/// What Windows can usually read the sound of.
pub const KINDS: [&str; 12] = [".mp4", ".mov", ".m4v", ".mkv", ".avi", ".wmv", ".webm", ".3gp", ".wav", ".wma", ".mp3", ".flac"];

/// Writes the sound of `from` into the new file `to`. `going` is asked now and then whether to go on.
/// When it stops or fails, nothing stays behind.
pub fn save(from: &str, to: &str, going: impl Fn() -> bool) -> Result<()> {
    if exists(to) {
        return Err(ERROR_FILE_EXISTS.into());
    }
    unsafe {
        MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
        let done = work(from, to, &going);
        _ = MFShutdown();
        if done.is_err() {
            _ = std::fs::remove_file(long(to).to_string_lossy());
        }
        done
    }
}

unsafe fn work(from: &str, to: &str, going: &dyn Fn() -> bool) -> Result<()> {
    unsafe {
        let reader = MFCreateSourceReaderFromURL(&h(from), None)?;
        let audio = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        reader.SetStreamSelection(audio, true)?; // fails when there is no sound in it
        let native = reader.GetNativeMediaType(audio, 0)?;
        let writer = MFCreateSinkWriterFromURL(&h(to), None, None)?;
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
