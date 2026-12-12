#[cfg(target_family = "wasm")]
fn main() {
    panic!("The Ganymede example needs a native audio device.");
}

#[cfg(not(target_family = "wasm"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{FromSample, SampleFormat, SizedSample};
    use sunvox_rs::Player;

    fn open<T: SizedSample + FromSample<f32>>(
        device: &cpal::Device,
        config: cpal::StreamConfig,
        mut player: Player,
    ) -> Result<cpal::Stream, cpal::Error> {
        let channels = usize::from(config.channels);
        let mut buffer = [[0.0; 2]; 1024];
        device.build_output_stream(
            config,
            move |output: &mut [T], _| {
                for chunk in output.chunks_mut(buffer.len() * channels) {
                    let stereo = &mut buffer[..chunk.len() / channels];
                    player.render(stereo);
                    for (frame, &[left, right]) in
                        chunk.chunks_exact_mut(channels).zip(stereo.iter())
                    {
                        // Leave headroom for peaks above full scale in the project.
                        if channels == 1 {
                            frame[0] = T::from_sample(0.375 * (left + right));
                        } else {
                            frame[0] = T::from_sample(0.75 * left);
                            frame[1] = T::from_sample(0.75 * right);
                            frame[2..].fill(T::EQUILIBRIUM);
                        }
                    }
                }
            },
            |err| eprintln!("Audio output failed: {err}"),
            None,
        )
    }

    let device = cpal::default_host()
        .default_output_device()
        .ok_or("no output device")?;
    let default = device.default_output_config()?;
    let config = default.config();
    if config.channels == 0 {
        return Err("no output channels".into());
    }
    let player = Player::ganymede(config.sample_rate)?;
    let stream = match default.sample_format() {
        SampleFormat::F32 => open::<f32>(&device, config, player),
        SampleFormat::I16 => open::<i16>(&device, config, player),
        SampleFormat::U16 => open::<u16>(&device, config, player),
        SampleFormat::I32 => open::<i32>(&device, config, player),
        format => return Err(format!("unsupported audio format {format}").into()),
    }?;
    stream.play()?;
    println!("Playing Ganymede by congusbongus. Press Enter to stop.");
    std::io::stdin().read_line(&mut String::new())?;
    Ok(())
}
