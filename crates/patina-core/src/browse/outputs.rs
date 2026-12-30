//! Output devices: looking for them, and applying the output settings.

use super::*;

impl Browser {
    /// Look up sound cards and output devices on a thread of their own;
    /// [`Self::poll_devices`] picks the answer up.
    pub(super) fn look_for_devices(&mut self) {
        if self.devices_job.is_some() {
            return;
        }
        let (tx, rx) = crossbeam_channel::bounded(1);
        let backend = self.config.output.backend;
        let spawned = std::thread::Builder::new()
            .name("patina-devices".into())
            .spawn(move || {
                let _ = tx.send((
                    exclusive::list_devices(),
                    crate::audio::output::list_outputs(backend),
                ));
            });
        match spawned {
            Ok(_) => self.devices_job = Some(rx),
            Err(_) => {
                self.devices = exclusive::list_devices();
                self.refresh_outputs();
                self.refresh_or_stale(Section::Settings);
            }
        }
    }

    pub(super) fn poll_devices(&mut self) {
        let Some(rx) = &self.devices_job else { return };
        match rx.try_recv() {
            Ok((devices, outputs)) => {
                self.devices_job = None;
                if devices != self.devices || outputs != self.outputs {
                    self.devices = devices;
                    self.outputs = outputs;
                    self.refresh_or_stale(Section::Settings);
                }
            }
            Err(crossbeam_channel::TryRecvError::Empty) => {}
            Err(crossbeam_channel::TryRecvError::Disconnected) => self.devices_job = None,
        }
    }

    pub(super) fn apply_output(&mut self) {
        self.output_moved = true;
        let o = &self.config.output;
        self.player.send(Command::SetOutput {
            backend: o.backend,
            device: o.device.clone(),
            buffer_ms: o.buffer_ms,
        });
    }

    pub(super) fn apply_output_format(&mut self) {
        self.output_moved = true;
        let o = &self.config.output;
        self.player.send(Command::SetOutputFormat {
            rate: o.rate,
            resampler: o.resampler,
            format: o.format,
            dither: o.dither,
        });
    }

    /// Have what others play on this device follow the output it's set to.
    pub(super) fn move_others(&mut self) {
        if !std::mem::take(&mut self.output_moved) {
            return;
        }
        self.moved_to = self.player.output_config();
        if let (Some(r), Some(cfg)) = (&self.receiver, &self.moved_to) {
            r.set_output(cfg.clone());
        }
        if let Some(cfg) = self.moved_to.clone() {
            self.move_room_here(&cfg);
        }
    }

    /// Look up the devices the output can play to again, for Settings and
    /// the bottom bar's device picker.
    pub fn refresh_outputs(&mut self) {
        self.outputs = crate::audio::output::list_outputs(self.config.output.backend);
    }

    /// Each kind of output has names of its own for devices: one picked
    /// under another kind isn't there, and would play nothing.
    pub(super) fn drop_foreign_device(&mut self) -> Result<(), config::ConfigError> {
        let Some(d) = &self.config.output.device else {
            return Ok(());
        };
        if self.outputs.iter().any(|o| o.id == *d) {
            return Ok(());
        }
        config::set_value(&self.config_path, "output", "device", "")?;
        self.config.output.device = None;
        Ok(())
    }

    /// The Device row, for a picker on the bottom bar. Looks the devices
    /// up again first, since they come and go.
    pub fn device_setting(&mut self) -> Option<Setting> {
        far!(self, DeviceSetting {});
        self.refresh_outputs();
        self.settings_row(&Key::Device)
    }

    pub(super) fn apply_bit_perfect(&self) {
        let o = &self.config.output;
        self.player.send(Command::SetBitPerfect {
            mode: o.bit_perfect,
            device: o.bit_perfect_device.clone(),
        });
    }
}
