use crate::audio_input::RealtimeIo;
use crate::meter::MeterBank;
use crate::midi::{AudioInput, RecordEvent, TakeStopReason};
use crate::transport::Transport;
use arc_swap::ArcSwap;
use cadence_core::Project;
use cadence_dsp::{LiveEvent, RENDER_BLOCK_FRAMES, RenderEngine, Stereo};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use crossbeam_queue::ArrayQueue;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Receiver;

pub fn start_output(
    project: Arc<ArcSwap<Project>>,
    transport: Arc<Transport>,
    live_rx: Receiver<LiveEvent>,
    meters: Arc<ArcSwap<MeterBank>>,
    input_queue: Arc<ArrayQueue<AudioInput>>,
    record_queue: Arc<ArrayQueue<RecordEvent>>,
    record_overflow: Arc<AtomicBool>,
) -> Result<(cpal::Stream, u32), String> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| "No default audio output device was found".to_string())?;
    let supported = device
        .default_output_config()
        .map_err(|error| format!("Could not inspect the output device: {error}"))?;
    let sample_rate = supported.sample_rate();
    let sample_format = supported.sample_format();
    let config = supported.config();
    let mut engine = RenderEngine::new(sample_rate);
    engine.prepare(&project.load(), 1_024);

    let stream = match sample_format {
        SampleFormat::F32 => build_stream::<f32>(
            &device,
            config,
            engine,
            project,
            transport,
            live_rx,
            meters,
            input_queue,
            record_queue,
            record_overflow,
        )?,
        SampleFormat::I16 => build_stream::<i16>(
            &device,
            config,
            engine,
            project,
            transport,
            live_rx,
            meters,
            input_queue,
            record_queue,
            record_overflow,
        )?,
        SampleFormat::U16 => build_stream::<u16>(
            &device,
            config,
            engine,
            project,
            transport,
            live_rx,
            meters,
            input_queue,
            record_queue,
            record_overflow,
        )?,
        SampleFormat::I32 => build_stream::<i32>(
            &device,
            config,
            engine,
            project,
            transport,
            live_rx,
            meters,
            input_queue,
            record_queue,
            record_overflow,
        )?,
        other => return Err(format!("Unsupported output sample format: {other:?}")),
    };
    stream
        .play()
        .map_err(|error| format!("Could not start audio output: {error}"))?;
    Ok((stream, sample_rate))
}

#[allow(clippy::too_many_arguments)]
fn build_stream<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut engine: RenderEngine,
    project: Arc<ArcSwap<Project>>,
    transport: Arc<Transport>,
    live_rx: Receiver<LiveEvent>,
    meters: Arc<ArcSwap<MeterBank>>,
    input_queue: Arc<ArrayQueue<AudioInput>>,
    record_queue: Arc<ArrayQueue<RecordEvent>>,
    record_overflow: Arc<AtomicBool>,
) -> Result<cpal::Stream, String>
where
    T: SizedSample + FromSample<f32> + Send + 'static,
{
    let mut io = RealtimeIo::new(input_queue, record_queue, record_overflow);
    let channels = usize::from(config.channels.max(1));
    let mut scratch = Vec::<Stereo>::new();
    let mut last_epoch = u64::MAX;
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                let frames = data.len() / channels;
                scratch.resize(frames, [0.0; 2]);
                let snapshot = project.load();
                render_realtime(
                    &mut engine,
                    &snapshot,
                    &transport,
                    &live_rx,
                    &mut scratch,
                    &mut last_epoch,
                    &mut io,
                );
                meters
                    .load()
                    .publish(engine.peak(), &snapshot, engine.track_peaks());
                for (frame, output) in data.chunks_mut(channels).enumerate() {
                    let stereo = scratch[frame];
                    for (channel, sample) in output.iter_mut().enumerate() {
                        let value = if channels == 1 {
                            (stereo[0] + stereo[1]) * 0.5
                        } else if channel == 0 {
                            stereo[0]
                        } else if channel == 1 {
                            stereo[1]
                        } else {
                            0.0
                        };
                        *sample = T::from_sample(value.clamp(-1.0, 1.0));
                    }
                }
            },
            move |error| eprintln!("Cadence audio error: {error}"),
            None,
        )
        .map_err(|error| format!("Could not build the audio stream: {error}"))
}

fn render_realtime(
    engine: &mut RenderEngine,
    project: &Project,
    transport: &Transport,
    live_rx: &Receiver<LiveEvent>,
    output: &mut [Stereo],
    last_epoch: &mut u64,
    io: &mut RealtimeIo,
) {
    output.fill([0.0; 2]);
    engine.reset_meter();
    let mut epoch = transport.epoch();
    if *last_epoch != epoch {
        engine.reset_preserving_meter();
        engine.prepare(project, 1_024);
        *last_epoch = epoch;
    }
    while let Ok(event) = live_rx.try_recv() {
        engine.handle_live_event(project, event);
    }

    if !transport.is_playing() {
        let beat = transport.position();
        io.process_pending(engine, project, transport, beat);
        engine.render_live_block(project, output.len(), output);
        return;
    }

    let loop_enabled = project.loop_enabled
        && project.loop_start.is_finite()
        && project.loop_end.is_finite()
        && project.loop_start >= 0.0
        && project.loop_end > project.loop_start;
    let beats_per_frame =
        f64::from(project.tempo.max(1.0)) / (60.0 * f64::from(engine.sample_rate()));
    let mut offset = 0;
    let mut iterations = 0;
    while offset < output.len() && iterations < 1_024 {
        iterations += 1;
        if !transport.is_playing() {
            break;
        }
        let start = transport.position();
        io.process_pending(engine, project, transport, start);
        if loop_enabled && (start < project.loop_start || start >= project.loop_end) {
            if transport.wrap_position(start, project.loop_start, epoch) {
                io.finish_take(engine, project, TakeStopReason::Loop, project.loop_end);
                engine.reset_preserving_meter();
                epoch = transport.epoch();
                *last_epoch = epoch;
                continue;
            }
            break;
        }

        let mut frames = (output.len() - offset).min(RENDER_BLOCK_FRAMES);
        if loop_enabled {
            let frames_to_end = ((project.loop_end - start) / beats_per_frame).floor();
            if frames_to_end <= 0.0 {
                if transport.wrap_position(start, project.loop_start, epoch) {
                    io.finish_take(engine, project, TakeStopReason::Loop, project.loop_end);
                    engine.reset_preserving_meter();
                    epoch = transport.epoch();
                    *last_epoch = epoch;
                    continue;
                }
                break;
            }
            frames = frames.min(frames_to_end as usize).max(1);
        }

        engine.render_block_realtime(project, start, frames, &mut output[offset..offset + frames]);
        offset += frames;
        let end = start + frames as f64 * beats_per_frame;
        if loop_enabled && project.loop_end - end <= beats_per_frame * 0.001 {
            if transport.wrap_position(start, project.loop_start, epoch) {
                io.finish_take(engine, project, TakeStopReason::Loop, project.loop_end);
                engine.reset_preserving_meter();
                epoch = transport.epoch();
                *last_epoch = epoch;
            } else {
                break;
            }
        } else if !transport.advance_position(start, end, epoch) {
            // A UI seek/stop or another timeline discontinuity won the race.
            // Leave its position untouched; the next callback resets at the
            // new epoch instead of overwriting it with this old block's end.
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadence_core::{InstrumentKind, InstrumentPreset};
    use std::sync::mpsc;

    fn test_project() -> Project {
        let mut project = Project::new("Realtime test");
        project.tempo = 120.0;
        project.loop_enabled = false;
        project.loop_end = 1.0;
        let track = project.add_track(InstrumentPreset::SupersawLead.instrument());
        {
            let track_mut = project.track_mut(track).unwrap();
            track_mut.effects.reverb_mix = 0.0;
            track_mut.effects.delay_mix = 0.0;
            if let InstrumentKind::Synth(params) = &mut track_mut.instrument.kind {
                params.attack = 0.001;
                params.release = 0.02;
                params.unison = 1;
            }
        }
        project.add_note(track, 0.0, 0.25, 60, 0.8).unwrap();
        project
    }

    #[test]
    fn paused_live_notes_render_without_moving_the_playhead() {
        let project = test_project();
        let track_id = project.tracks[0].id;
        let transport = Transport::new();
        transport.seek(2.5);
        let (tx, rx) = mpsc::channel();
        tx.send(LiveEvent::NoteOn {
            track_id,
            pitch: 60,
            velocity: 0.9,
        })
        .unwrap();
        let mut engine = RenderEngine::new(8_000);
        let mut output = vec![[0.0; 2]; 256];
        let mut epoch = u64::MAX;
        render_realtime(
            &mut engine,
            &project,
            &transport,
            &rx,
            &mut output,
            &mut epoch,
            &mut RealtimeIo::default(),
        );
        assert_eq!(transport.position(), 2.5);
        assert!(engine.peak() > 0.0001);
    }

    #[test]
    fn paused_timed_audition_renders_and_releases_without_note_off() {
        let project = test_project();
        let track_id = project.tracks[0].id;
        let transport = Transport::new();
        transport.seek(2.5);
        let (tx, rx) = mpsc::channel();
        tx.send(LiveEvent::Audition {
            track_id,
            pitch: 64,
            velocity: 0.9,
            duration_seconds: 0.02,
        })
        .unwrap();
        let mut engine = RenderEngine::new(8_000);
        let mut output = vec![[0.0; 2]; 64];
        let mut epoch = u64::MAX;
        render_realtime(
            &mut engine,
            &project,
            &transport,
            &rx,
            &mut output,
            &mut epoch,
            &mut RealtimeIo::default(),
        );
        assert_eq!(transport.position(), 2.5);
        assert!(engine.peak() > 0.0001, "audition was silent");
        assert_eq!(engine.active_voices(), 1);

        // The UI sends no NoteOff: the realtime path must finish the gate itself.
        for _ in 0..4 {
            let mut block = vec![[0.0; 2]; 1_024];
            render_realtime(
                &mut engine,
                &project,
                &transport,
                &rx,
                &mut block,
                &mut epoch,
                &mut RealtimeIo::default(),
            );
        }
        assert_eq!(engine.active_voices(), 0, "audition voice got stuck");
    }

    #[test]
    fn demo_pad_audition_has_audible_level() {
        let project = Project::demo();
        let track_id = project.tracks[0].id;
        let transport = Transport::new();
        let (tx, rx) = mpsc::channel();
        tx.send(LiveEvent::Audition {
            track_id,
            pitch: 52,
            velocity: 0.58,
            duration_seconds: crate::app::NOTE_AUDITION_SECONDS,
        })
        .unwrap();
        let mut engine = RenderEngine::new(48_000);
        let mut epoch = u64::MAX;
        let mut peak = 0.0_f32;
        for _ in 0..160 {
            let mut block = vec![[0.0; 2]; 480];
            render_realtime(
                &mut engine,
                &project,
                &transport,
                &rx,
                &mut block,
                &mut epoch,
                &mut RealtimeIo::default(),
            );
            peak = peak.max(engine.peak());
        }
        assert!(
            peak > 0.05,
            "pad audition did not get past its slow attack: {peak}"
        );
    }

    #[test]
    fn loop_wraps_inside_a_single_device_buffer() {
        let mut project = test_project();
        project.loop_enabled = true;
        project.loop_start = 0.0;
        project.loop_end = 0.01; // 40 frames at 120 BPM and 8 kHz.
        let transport = Transport::new();
        transport.set_playing(true);
        let (_tx, rx) = mpsc::channel();
        let mut engine = RenderEngine::new(8_000);
        let mut output = vec![[0.0; 2]; 128];
        let mut epoch = u64::MAX;
        render_realtime(
            &mut engine,
            &project,
            &transport,
            &rx,
            &mut output,
            &mut epoch,
            &mut RealtimeIo::default(),
        );
        assert!((transport.position() - 0.002).abs() < 0.000_000_001);
        assert!(
            output
                .iter()
                .all(|frame| frame[0].is_finite() && frame[1].is_finite())
        );
    }

    #[test]
    fn invalid_loop_range_is_ignored_without_stalling() {
        let mut project = test_project();
        project.loop_enabled = true;
        project.loop_start = 2.0;
        project.loop_end = 1.0;
        let transport = Transport::new();
        transport.set_playing(true);
        let (_tx, rx) = mpsc::channel();
        let mut engine = RenderEngine::new(8_000);
        let mut output = vec![[0.0; 2]; 64];
        let mut epoch = u64::MAX;
        render_realtime(
            &mut engine,
            &project,
            &transport,
            &rx,
            &mut output,
            &mut epoch,
            &mut RealtimeIo::default(),
        );
        assert!((transport.position() - 0.016).abs() < 0.000_000_001);
    }
}
