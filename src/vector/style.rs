use crate::config::{BoxError, StyleConfig};

const DEFAULT_FILL: [u8; 4] = [64, 125, 200, 110];
const DEFAULT_STROKE: [u8; 4] = [25, 70, 140, 230];
const DEFAULT_POINT: [u8; 4] = [215, 80, 60, 255];

#[derive(Clone)]
pub(crate) struct RenderStyle {
    pub(crate) fill: [u8; 4],
    pub(crate) stroke: [u8; 4],
    pub(crate) point: [u8; 4],
    pub(crate) width: f32,
    pub(crate) min_zoom: u32,
    pub(crate) max_zoom: u32,
    pub(crate) label: Option<String>,
}

impl RenderStyle {
    pub(crate) fn from_config(cfg: Option<&StyleConfig>) -> Result<Self, BoxError> {
        let Some(cfg) = cfg else {
            return Ok(Self {
                fill: DEFAULT_FILL,
                stroke: DEFAULT_STROKE,
                point: DEFAULT_POINT,
                width: 1.0,
                min_zoom: 0,
                max_zoom: 24,
                label: None,
            });
        };
        let opacity = cfg.opacity.unwrap_or(1.0);
        let fill = match &cfg.fill {
            Some(raw) => with_opacity(parse_color(raw, "style.fill")?, opacity),
            None => with_opacity(DEFAULT_FILL, opacity),
        };
        let stroke = match &cfg.stroke {
            Some(raw) => with_opacity(parse_color(raw, "style.stroke")?, opacity),
            None => with_opacity(DEFAULT_STROKE, opacity),
        };
        let point = match &cfg.fill {
            Some(_) => fill,
            None => with_opacity(DEFAULT_POINT, opacity),
        };
        Ok(Self {
            fill,
            stroke,
            point,
            width: cfg.width.unwrap_or(1.0),
            min_zoom: cfg.min_zoom.unwrap_or(0),
            max_zoom: cfg.max_zoom.unwrap_or(24),
            label: cfg.label.clone(),
        })
    }

    pub fn visible_at(&self, z: u32) -> bool {
        z >= self.min_zoom && z <= self.max_zoom
    }
}

/// Effective fill/stroke/label for a legend swatch.
pub(crate) fn legend_colors(
    cfg: Option<&StyleConfig>,
) -> Result<([u8; 4], [u8; 4], Option<String>), BoxError> {
    let style = RenderStyle::from_config(cfg)?;
    Ok((style.fill, style.stroke, style.label))
}

pub(crate) fn parse_color(raw: &str, field: &str) -> Result<[u8; 4], BoxError> {
    let hex = raw.trim().trim_start_matches('#');
    let digits: Vec<u8> = hex
        .chars()
        .map(|c| c.to_digit(16).map(|d| d as u8))
        .collect::<Option<Vec<_>>>()
        .unwrap_or_default();
    match digits.len() {
        3 => Ok([
            digits[0] * 17,
            digits[1] * 17,
            digits[2] * 17,
            255,
        ]),
        4 => Ok([
            digits[0] * 17,
            digits[1] * 17,
            digits[2] * 17,
            digits[3] * 17,
        ]),
        6 => Ok([digits[0] * 16 + digits[1], digits[2] * 16 + digits[3], digits[4] * 16 + digits[5], 255]),
        8 => Ok([
            digits[0] * 16 + digits[1],
            digits[2] * 16 + digits[3],
            digits[4] * 16 + digits[5],
            digits[6] * 16 + digits[7],
        ]),
        _ => Err(format!("{field}: expected #rgb, #rgba, #rrggbb or #rrggbbaa").into()),
    }
}

fn with_opacity(color: [u8; 4], opacity: f32) -> [u8; 4] {
    [color[0], color[1], color[2], (color[3] as f32 * opacity).round().clamp(0.0, 255.0) as u8]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_colours() {
        assert_eq!(parse_color("#f80", "test").unwrap(), [255, 136, 0, 255]);
        assert_eq!(parse_color("11223344", "test").unwrap(), [17, 34, 51, 68]);
        assert!(parse_color("nope", "test").is_err());
    }
}
