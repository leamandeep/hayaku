use crate::config::{normalize_color_stops, BoxError, ColorStop, StyleConfig};
use crate::vector::style::{parse_color, RenderStyle};

// OGC scale denominator at Web Mercator zoom 0 (0.28 mm pixel).
const SCALE_AT_Z0: f64 = 559_082_264.7;

pub fn parse_sld(xml: &str) -> Result<StyleConfig, BoxError> {
    let mut acc = Accumulator::default();
    let mut stack: Vec<String> = Vec::new();
    let mut css_target: Option<CssTarget> = None;
    let bytes = xml.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            let start = i;
            while i < bytes.len() && bytes[i] != b'<' {
                i += 1;
            }
            let text = unescape_xml(xml[start..i].trim());
            if !text.is_empty() {
                handle_text(&mut acc, &stack, css_target, &text)?;
            }
            continue;
        }
        if xml[i..].starts_with("<!--") {
            i = xml[i + 4..].find("-->").map(|p| i + 4 + p + 3).unwrap_or(bytes.len());
            continue;
        }
        if xml[i..].starts_with("<![CDATA[") {
            if let Some(pos) = xml[i + 9..].find("]]>") {
                let text = &xml[i + 9..i + 9 + pos];
                handle_text(&mut acc, &stack, css_target, text.trim())?;
                i = i + 9 + pos + 3;
            } else {
                break;
            }
            continue;
        }
        if xml[i..].starts_with("<?") || xml[i..].starts_with("<!") {
            i = xml[i..].find('>').map(|p| i + p + 1).unwrap_or(bytes.len());
            continue;
        }
        let Some(rel_end) = find_tag_end(&xml[i..]) else {
            return Err("invalid SLD XML: unclosed tag".into());
        };
        let inner = &xml[i + 1..i + rel_end];
        i = i + rel_end + 1;
        if let Some(closing) = inner.strip_prefix('/') {
            let name = local_name(closing.trim());
            while let Some(top) = stack.pop() {
                if top == name {
                    break;
                }
            }
            if name == "CssParameter" || name == "SvgParameter" {
                css_target = None;
            }
            continue;
        }
        let self_closing = inner.ends_with('/');
        let content = inner.trim_end_matches('/').trim();
        let name_end = content
            .find(|c: char| c.is_whitespace())
            .unwrap_or(content.len());
        let raw_name = &content[..name_end];
        let name = local_name(raw_name);
        let attrs = &content[name_end..];
        if name == "ColorMapEntry" {
            let color_raw = attr_value(attrs, "color").unwrap_or_default();
            let quantity = attr_value(attrs, "quantity").unwrap_or_default();
            if !color_raw.is_empty() && !quantity.is_empty() {
                parse_color(&color_raw, "SLD ColorMapEntry")?;
                let value: f32 = quantity.parse().map_err(|_| {
                    format!("invalid SLD ColorMapEntry quantity {quantity:?}")
                })?;
                if value.is_nan() {
                    return Err(format!("invalid SLD ColorMapEntry quantity {quantity:?}").into());
                }
                acc.stops.push(ColorStop {
                    value,
                    color: if color_raw.starts_with('#') { color_raw.to_string() } else { format!("#{color_raw}") },
                });
                acc.recognized = true;
            }
            continue;
        }
        if name == "CssParameter" || name == "SvgParameter" {
            let in_text = stack.iter().any(|t| t == "TextSymbolizer");
            let in_fill = stack.iter().any(|t| t == "Fill");
            let in_stroke = stack.iter().any(|t| t == "Stroke");
            let param = attr_value(attrs, "name").unwrap_or_default().to_ascii_lowercase();
            css_target = if in_text {
                None
            } else {
                match param.as_str() {
                    "fill" if in_fill => Some(CssTarget::Fill),
                    "fill-opacity" if in_fill => Some(CssTarget::FillOpacity),
                    "stroke" if in_stroke => Some(CssTarget::Stroke),
                    "stroke-opacity" if in_stroke => Some(CssTarget::StrokeOpacity),
                    "stroke-width" if in_stroke => Some(CssTarget::Width),
                    "opacity" => Some(CssTarget::Opacity),
                    _ => None,
                }
            };
        }
        if !self_closing {
            stack.push(name.to_string());
        } else if name == "CssParameter" || name == "SvgParameter" {
            css_target = None;
        }
    }
    acc.finish()
}

#[derive(Clone, Copy)]
enum CssTarget {
    Fill,
    Stroke,
    Width,
    FillOpacity,
    StrokeOpacity,
    Opacity,
}

#[derive(Default)]
struct Accumulator {
    fill: Option<String>,
    stroke: Option<String>,
    width: Option<f32>,
    fill_opacity: Option<f32>,
    stroke_opacity: Option<f32>,
    opacity: Option<f32>,
    min_scale: Option<f64>,
    max_scale: Option<f64>,
    label: Option<String>,
    stops: Vec<ColorStop>,
    recognized: bool,
}

impl Accumulator {
    fn finish(self) -> Result<StyleConfig, BoxError> {
        if !self.recognized {
            return Err("SLD contains no supported style settings (symbolizer colours, width, opacity, scale range or label)".into());
        }
        let mut style = StyleConfig::default();
        style.fill = self.fill;
        style.stroke = self.stroke;
        if let Some(width) = self.width {
            if (width - 1.0).abs() > 1e-3 {
                style.width = Some(width);
            }
        }
        if let Some(opacity) = self
            .opacity
            .or(self.fill_opacity)
            .or(self.stroke_opacity)
        {
            if (opacity - 1.0).abs() > 1e-3 {
                style.opacity = Some(opacity);
            }
        }
        if let Some(denom) = self.min_scale {
            let max_zoom = zoom_floor(denom)?.min(24);
            if max_zoom < 24 {
                style.max_zoom = Some(max_zoom);
            }
        }
        if let Some(denom) = self.max_scale {
            let min_zoom = zoom_floor(denom)? + 1;
            if min_zoom > 0 {
                style.min_zoom = Some(min_zoom.min(24));
            }
        }
        if let (Some(min), Some(max)) = (style.min_zoom, style.max_zoom) {
            if min > max {
                return Err(format!(
                    "SLD scale range maps to min_zoom {min} > max_zoom {max}"
                )
                .into());
            }
        }
        style.label = self.label.filter(|s| !s.trim().is_empty());
        let mut stops = self.stops;
        stops.sort_by(|a, b| a.value.total_cmp(&b.value));
        normalize_color_stops(&mut stops);
        style.color_ramp = stops;
        Ok(style)
    }
}

fn handle_text(
    acc: &mut Accumulator,
    stack: &[String],
    css_target: Option<CssTarget>,
    text: &str,
) -> Result<(), BoxError> {
    let Some(top) = stack.last().map(String::as_str) else {
        return Ok(());
    };
    if top == "CssParameter" || top == "SvgParameter" {
        if let Some(target) = css_target {
            match target {
                CssTarget::Fill => {
                    parse_color(text, "SLD fill").map_err(|_| format!("unsupported SLD colour {text:?}"))?;
                    if acc.fill.is_none() {
                        acc.fill = Some(if text.starts_with('#') { text.to_string() } else { format!("#{text}") });
                    }
                    acc.recognized = true;
                }
                CssTarget::Stroke => {
                    parse_color(text, "SLD stroke").map_err(|_| format!("unsupported SLD colour {text:?}"))?;
                    if acc.stroke.is_none() {
                        acc.stroke = Some(if text.starts_with('#') { text.to_string() } else { format!("#{text}") });
                    }
                    acc.recognized = true;
                }
                CssTarget::Width => {
                    let value: f32 = text.parse().map_err(|_| format!("invalid SLD stroke-width {text:?}"))?;
                    if !value.is_finite() || value <= 0.0 {
                        return Err(format!("invalid SLD stroke-width {text:?}").into());
                    }
                    acc.width = Some(value);
                    acc.recognized = true;
                }
                CssTarget::FillOpacity => {
                    acc.fill_opacity = Some(parse_opacity(text)?);
                    acc.recognized = true;
                }
                CssTarget::StrokeOpacity => {
                    acc.stroke_opacity = Some(parse_opacity(text)?);
                    acc.recognized = true;
                }
                CssTarget::Opacity => {
                    acc.opacity = Some(parse_opacity(text)?);
                    acc.recognized = true;
                }
            }
        }
    } else if top == "MinScaleDenominator" {
        let value: f64 = text.parse().map_err(|_| format!("invalid MinScaleDenominator {text:?}"))?;
        if value > 0.0 {
            acc.min_scale = Some(value);
            acc.recognized = true;
        }
    } else if top == "MaxScaleDenominator" {
        let value: f64 = text.parse().map_err(|_| format!("invalid MaxScaleDenominator {text:?}"))?;
        if value > 0.0 {
            acc.max_scale = Some(value);
            acc.recognized = true;
        }
    } else if top == "PropertyName" && stack.iter().any(|t| t == "TextSymbolizer") {
        acc.label = Some(text.to_string());
        acc.recognized = true;
    } else if top == "Label" && stack.iter().any(|t| t == "TextSymbolizer") && acc.label.is_none() {
        acc.label = Some(text.to_string());
        acc.recognized = true;
    }
    Ok(())
}

fn parse_opacity(text: &str) -> Result<f32, BoxError> {
    let value: f32 = text.parse().map_err(|_| format!("invalid SLD opacity {text:?}"))?;
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err(format!("SLD opacity must be between 0 and 1, got {text:?}").into());
    }
    Ok(value)
}

fn zoom_floor(denominator: f64) -> Result<u32, BoxError> {
    if !denominator.is_finite() || denominator <= 0.0 {
        return Err("SLD scale denominator must be greater than 0".into());
    }
    let z = ((SCALE_AT_Z0 / denominator).log2() + 1e-6).floor();
    Ok(z.clamp(0.0, 24.0) as u32)
}

fn scale_for_zoom(zoom: u32) -> f64 {
    SCALE_AT_Z0 / 2f64.powi(zoom as i32)
}

fn find_tag_end(s: &str) -> Option<usize> {
    let mut quote: Option<u8> = None;
    for (idx, b) in s.bytes().enumerate() {
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else if b == b'"' || b == b'\'' {
            quote = Some(b);
        } else if b == b'>' {
            return Some(idx);
        }
    }
    None
}

fn local_name(raw: &str) -> &str {
    raw.rsplit(':').next().unwrap_or(raw)
}

fn attr_value<'a>(attrs: &'a str, wanted: &str) -> Option<&'a str> {
    for quote in ['"', '\''] {
        let needle = format!("{wanted}={quote}");
        let mut rest = attrs;
        while let Some(pos) = rest.find(&needle) {
            let before = rest[..pos].chars().last();
            let boundary = before.is_none_or(|c| c.is_whitespace());
            let value_start = pos + needle.len();
            let tail = &rest[value_start..];
            if boundary && let Some(end) = tail.find(quote) {
                return Some(&tail[..end]);
            }
            rest = tail;
        }
    }
    None
}

fn unescape_xml(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub fn write_sld(layer_name: &str, style: Option<&StyleConfig>) -> Result<String, BoxError> {
    if let Some(cfg) = style {
        if !cfg.color_ramp.is_empty() {
            let layer = escape_xml(layer_name);
            let mut entries = cfg.color_ramp.clone();
            entries.sort_by(|a, b| a.value.total_cmp(&b.value));
            let colors: String = entries
                .iter()
                .map(|s| {
                    format!(
                        "\n              <ColorMapEntry color=\"{}\" quantity=\"{}\" label=\"{}\" />",
                        escape_xml(&s.color),
                        fmt_num(s.value as f64),
                        fmt_num(s.value as f64),
                    )
                })
                .collect();
            return Ok(format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<StyledLayerDescriptor version=\"1.0.0\" xmlns=\"http://www.opengis.net/sld\" xmlns:ogc=\"http://www.opengis.net/ogc\" xmlns:xlink=\"http://www.w3.org/1999/xlink\">\n  <NamedLayer>\n    <Name>{layer}</Name>\n    <UserStyle>\n      <Name>{layer}</Name>\n      <Title>{layer} style</Title>\n      <FeatureTypeStyle>\n        <Rule>\n          <RasterSymbolizer>\n            <ColorMap>{colors}\n            </ColorMap>\n          </RasterSymbolizer>\n        </Rule>\n      </FeatureTypeStyle>\n    </UserStyle>\n  </NamedLayer>\n</StyledLayerDescriptor>\n"
            ));
        }
    }
    let style = RenderStyle::from_config(style)?;
    let layer = escape_xml(layer_name);
    let fill_rgb = rgb(style.fill);
    let stroke_rgb = rgb(style.stroke);
    let fill_opacity = fmt_num(style.fill[3] as f64 / 255.0);
    let stroke_opacity = fmt_num(style.stroke[3] as f64 / 255.0);
    let width = fmt_num(style.width as f64);
    let mut scales = String::new();
    if style.max_zoom < 24 {
        scales.push_str(&format!(
            "\n        <MinScaleDenominator>{:.0}</MinScaleDenominator>",
            scale_for_zoom(style.max_zoom)
        ));
    }
    if style.min_zoom > 0 {
        scales.push_str(&format!(
            "\n        <MaxScaleDenominator>{:.0}</MaxScaleDenominator>",
            scale_for_zoom(style.min_zoom) * 1.0001
        ));
    }
    let label = style
        .label
        .as_ref()
        .map(|field| {
            format!(
                "\n        <TextSymbolizer>\n          <Label><ogc:PropertyName>{}</ogc:PropertyName></Label>\n          <Fill>\n            <CssParameter name=\"fill\">{stroke_rgb}</CssParameter>\n            <CssParameter name=\"fill-opacity\">{stroke_opacity}</CssParameter>\n          </Fill>\n        </TextSymbolizer>",
                escape_xml(field)
            )
        })
        .unwrap_or_default();
    let point_size = fmt_num((style.width.max(2.0) * 2.0) as f64);
    Ok(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<StyledLayerDescriptor version=\"1.0.0\" xmlns=\"http://www.opengis.net/sld\" xmlns:ogc=\"http://www.opengis.net/ogc\" xmlns:xlink=\"http://www.w3.org/1999/xlink\">\n  <NamedLayer>\n    <Name>{layer}</Name>\n    <UserStyle>\n      <Name>{layer}</Name>\n      <Title>{layer} style</Title>\n      <FeatureTypeStyle>\n        <Rule>{scales}\n        <PolygonSymbolizer>\n          <Fill>\n            <CssParameter name=\"fill\">{fill_rgb}</CssParameter>\n            <CssParameter name=\"fill-opacity\">{fill_opacity}</CssParameter>\n          </Fill>\n          <Stroke>\n            <CssParameter name=\"stroke\">{stroke_rgb}</CssParameter>\n            <CssParameter name=\"stroke-width\">{width}</CssParameter>\n            <CssParameter name=\"stroke-opacity\">{stroke_opacity}</CssParameter>\n          </Stroke>\n        </PolygonSymbolizer>\n        <LineSymbolizer>\n          <Stroke>\n            <CssParameter name=\"stroke\">{stroke_rgb}</CssParameter>\n            <CssParameter name=\"stroke-width\">{width}</CssParameter>\n            <CssParameter name=\"stroke-opacity\">{stroke_opacity}</CssParameter>\n          </Stroke>\n        </LineSymbolizer>\n        <PointSymbolizer>\n          <Graphic>\n            <Mark>\n              <WellKnownName>circle</WellKnownName>\n              <Fill>\n                <CssParameter name=\"fill\">{fill_rgb}</CssParameter>\n                <CssParameter name=\"fill-opacity\">{fill_opacity}</CssParameter>\n              </Fill>\n              <Stroke>\n                <CssParameter name=\"stroke\">{stroke_rgb}</CssParameter>\n                <CssParameter name=\"stroke-width\">{width}</CssParameter>\n                <CssParameter name=\"stroke-opacity\">{stroke_opacity}</CssParameter>\n              </Stroke>\n            </Mark>\n            <Size>{point_size}</Size>\n          </Graphic>\n        </PointSymbolizer>{label}\n        </Rule>\n      </FeatureTypeStyle>\n    </UserStyle>\n  </NamedLayer>\n</StyledLayerDescriptor>\n"
    ))
}

fn rgb(color: [u8; 4]) -> String {
    format!("#{:02x}{:02x}{:02x}", color[0], color[1], color[2])
}

fn fmt_num(value: f64) -> String {
    let s = format!("{value:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_geoserver_sld_subset() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<sld:StyledLayerDescriptor xmlns:sld="http://www.opengis.net/sld" xmlns:ogc="http://www.opengis.net/ogc" version="1.0.0">
  <sld:NamedLayer>
    <sld:UserStyle>
      <sld:FeatureTypeStyle>
        <sld:Rule>
          <sld:MinScaleDenominator>545979</sld:MinScaleDenominator>
          <sld:MaxScaleDenominator>2795411</sld:MaxScaleDenominator>
          <sld:PolygonSymbolizer>
            <sld:Fill>
              <sld:CssParameter name="fill">#336699</sld:CssParameter>
              <sld:CssParameter name="fill-opacity">0.7</sld:CssParameter>
            </sld:Fill>
            <sld:Stroke>
              <sld:CssParameter name="stroke">#112233</sld:CssParameter>
              <sld:CssParameter name="stroke-width">2.5</sld:CssParameter>
            </sld:Stroke>
          </sld:PolygonSymbolizer>
          <sld:TextSymbolizer>
            <sld:Label><ogc:PropertyName>name</ogc:PropertyName></sld:Label>
          </sld:TextSymbolizer>
        </sld:Rule>
      </sld:FeatureTypeStyle>
    </sld:UserStyle>
  </sld:NamedLayer>
</sld:StyledLayerDescriptor>"#;
        let style = parse_sld(xml).unwrap();
        assert_eq!(style.fill.as_deref(), Some("#336699"));
        assert_eq!(style.stroke.as_deref(), Some("#112233"));
        assert_eq!(style.width, Some(2.5));
        assert_eq!(style.opacity, Some(0.7));
        assert_eq!(style.label.as_deref(), Some("name"));
        assert_eq!(style.max_zoom, Some(10));
        assert_eq!(style.min_zoom, Some(8));
    }

    #[test]
    fn exports_and_reimports_style() {
        let style = StyleConfig {
            fill: Some("#ff0000".into()),
            stroke: Some("#00ff00".into()),
            width: Some(3.0),
            opacity: Some(0.5),
            min_zoom: Some(2),
            max_zoom: Some(10),
            label: Some("name".into()),
            color_ramp: Vec::new(),
        };
        let xml = write_sld("roads", Some(&style)).unwrap();
        assert!(xml.contains("<PolygonSymbolizer>"));
        assert!(xml.contains("<TextSymbolizer>"));
        let back = parse_sld(&xml).unwrap();
        assert_eq!(back.fill.as_deref(), Some("#ff0000"));
        assert_eq!(back.stroke.as_deref(), Some("#00ff00"));
        assert_eq!(back.width, Some(3.0));
        assert!((back.opacity.unwrap() - 0.5).abs() < 0.01);
        assert_eq!(back.min_zoom, Some(2));
        assert_eq!(back.max_zoom, Some(10));
        assert_eq!(back.label.as_deref(), Some("name"));
    }
}
