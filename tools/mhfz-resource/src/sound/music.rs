//! Decode a local Frontier EXF BGM track with its authored loop.
use crate::crypto::Exf;
use anyhow::{Context, Result, ensure};
use lewton::inside_ogg::OggStreamReader;
use mhgu_resource::opus::{self, Pcm, SwitchOpusMeta};
use std::{fs, io::Cursor, path::Path};

pub struct Music {
    pub name: &'static str,
    pub start: u32,
    pub end: u32,
}

impl Music {
    pub fn convert(self, dat: &Path) -> Result<(Vec<u8>, SwitchOpusMeta)> {
        let path = dat.join("sound/mus").join(self.name);
        let bytes = fs::read(&path).with_context(|| format!("read {}", path.display()))?;
        let exf = Exf::parse(&bytes)?;
        exf.validate_filename(self.name.as_bytes())?;
        let ogg = exf.decode()?.into_inner();
        let mut reader = OggStreamReader::new(Cursor::new(ogg))?;
        let channels = u16::from(reader.ident_hdr.audio_channels);
        let sample_rate = reader.ident_hdr.audio_sample_rate;
        ensure!(
            (channels, sample_rate) == (2, 48_000),
            "unexpected format for {}",
            self.name
        );
        let mut samples = Vec::new();
        while let Some(packet) = reader.read_dec_packet_itl()? {
            samples.extend(packet);
        }
        ensure!(
            samples.len() / 2 >= self.end as usize,
            "truncated loop in {}",
            self.name
        );
        let (bytes, meta) = opus::convert_pcm_to_switch_opus(Pcm {
            channels,
            sample_rate,
            loop_start: self.start,
            loop_end: self.end,
            samples: &samples,
        })?;
        ensure!(
            (meta.loop_start, meta.loop_end) == (self.start, self.end),
            "loop changed while converting {}",
            self.name
        );
        Ok((bytes, meta))
    }
}
