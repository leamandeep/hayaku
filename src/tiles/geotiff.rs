use crate::config::BoxError;

/// Minimal uncompressed Float32 multi-band GeoTIFF writer for WCS raw coverages.
pub(crate) fn encode_f32(
    width: u32,
    height: u32,
    bands: usize,
    pixels: &[f32],
    bbox: [f64; 4],
    epsg: u16,
    nodata: Option<f64>,
) -> Result<Vec<u8>, BoxError> {
    if width == 0 || height == 0 || bands == 0 {
        return Err("invalid GeoTIFF dimensions".into());
    }
    let expected = width as usize * height as usize * bands;
    if pixels.len() != expected {
        return Err(format!("GeoTIFF pixel count mismatch: got {}, expected {expected}", pixels.len()).into());
    }

    let mut entries: Vec<Entry> = Vec::new();
    entries.push(Entry::long(256, vec![width]));
    entries.push(Entry::long(257, vec![height]));
    entries.push(Entry::short(258, vec![32; bands]));
    entries.push(Entry::short(259, vec![1]));
    entries.push(Entry::short(262, vec![if bands >= 3 { 2 } else { 1 }]));
    entries.push(Entry::short(277, vec![bands as u16]));
    entries.push(Entry::long(278, vec![height]));
    entries.push(Entry::short(284, vec![1]));
    entries.push(Entry::short(339, vec![3; bands]));
    if bands > 3 {
        entries.push(Entry::short(338, vec![0; bands - 3]));
    }
    let dx = (bbox[2] - bbox[0]) / width as f64;
    let dy = (bbox[3] - bbox[1]) / height as f64;
    entries.push(Entry::double(33550, vec![dx, dy.abs(), 0.0]));
    entries.push(Entry::double(33922, vec![0.0, 0.0, 0.0, bbox[0], bbox[3], 0.0]));
    entries.push(Entry::short(34735, geo_key_directory(epsg)));
    if let Some(nd) = nodata.filter(|v| v.is_finite()) {
        let mut text = format!("{nd}").into_bytes();
        text.push(0);
        entries.push(Entry::ascii(42113, text));
    }
    entries.push(Entry::long(273, vec![0]));
    entries.push(Entry::long(279, vec![(expected * 4) as u32]));

    entries.sort_by_key(|entry| entry.tag);

    let entry_count = entries.len();
    let ifd_offset = 8usize;
    let ifd_size = 2 + entry_count * 12 + 4;
    let mut data_offset = align4(ifd_offset + ifd_size);
    let mut external = Vec::<(usize, Vec<u8>)>::new();
    for entry in &mut entries {
        let bytes = entry.value_bytes();
        if bytes.len() > 4 {
            entry.offset = Some(data_offset as u32);
            external.push((data_offset, bytes));
            data_offset = align4(data_offset + entry.byte_len());
        }
    }
    let pixel_offset = data_offset;
    if let Some(offset_tag) = entries.iter_mut().find(|entry| entry.tag == 273) {
        offset_tag.values_u32 = vec![pixel_offset as u32];
    }

    let total = pixel_offset + expected * 4;
    let mut out = vec![0u8; total];
    out[0..2].copy_from_slice(b"II");
    out[2..4].copy_from_slice(&42u16.to_le_bytes());
    out[4..8].copy_from_slice(&(ifd_offset as u32).to_le_bytes());
    out[ifd_offset..ifd_offset + 2].copy_from_slice(&(entry_count as u16).to_le_bytes());
    let mut pos = ifd_offset + 2;
    for entry in &entries {
        out[pos..pos + 2].copy_from_slice(&entry.tag.to_le_bytes());
        out[pos + 2..pos + 4].copy_from_slice(&entry.kind.to_le_bytes());
        out[pos + 4..pos + 8].copy_from_slice(&(entry.count() as u32).to_le_bytes());
        let bytes = entry.value_bytes();
        if let Some(offset) = entry.offset {
            out[pos + 8..pos + 12].copy_from_slice(&offset.to_le_bytes());
        } else {
            out[pos + 8..pos + 8 + bytes.len()].copy_from_slice(&bytes);
        }
        pos += 12;
    }
    out[pos..pos + 4].copy_from_slice(&0u32.to_le_bytes());
    for (offset, bytes) in external {
        out[offset..offset + bytes.len()].copy_from_slice(&bytes);
    }
    for (i, value) in pixels.iter().enumerate() {
        let p = pixel_offset + i * 4;
        out[p..p + 4].copy_from_slice(&value.to_le_bytes());
    }
    Ok(out)
}

fn align4(n: usize) -> usize {
    (n + 3) & !3
}

fn geo_key_directory(epsg: u16) -> Vec<u16> {
    let mut keys: Vec<[u16; 4]> = vec![
        [1024, 0, 1, if epsg == 4326 { 2 } else { 1 }],
        [1025, 0, 1, 1],
    ];
    if epsg == 4326 {
        keys.push([2048, 0, 1, 4326]);
    } else {
        keys.push([3072, 0, 1, epsg]);
    }
    let mut out = vec![1, 1, 0, keys.len() as u16];
    for key in keys {
        out.extend_from_slice(&key);
    }
    out
}

struct Entry {
    tag: u16,
    kind: u16,
    values_u16: Vec<u16>,
    values_u32: Vec<u32>,
    values_f64: Vec<f64>,
    raw: Option<Vec<u8>>,
    count: u32,
    offset: Option<u32>,
}

impl Entry {
    fn short(tag: u16, values: Vec<u16>) -> Self {
        let count = values.len() as u32;
        Self { tag, kind: 3, values_u16: values, values_u32: Vec::new(), values_f64: Vec::new(), raw: None, count, offset: None }
    }

    fn long(tag: u16, values: Vec<u32>) -> Self {
        let count = values.len() as u32;
        Self { tag, kind: 4, values_u16: Vec::new(), values_u32: values, values_f64: Vec::new(), raw: None, count, offset: None }
    }

    fn double(tag: u16, values: Vec<f64>) -> Self {
        let count = values.len() as u32;
        Self { tag, kind: 12, values_u16: Vec::new(), values_u32: Vec::new(), values_f64: values, raw: None, count, offset: None }
    }

    fn ascii(tag: u16, bytes: Vec<u8>) -> Self {
        let count = bytes.len() as u32;
        Self { tag, kind: 2, values_u16: Vec::new(), values_u32: Vec::new(), values_f64: Vec::new(), raw: Some(bytes), count, offset: None }
    }

    fn count(&self) -> u32 {
        self.count
    }

    fn byte_len(&self) -> usize {
        match self.kind {
            2 => self.raw.as_ref().map_or(0, Vec::len),
            3 => self.values_u16.len() * 2,
            4 => self.values_u32.len() * 4,
            12 => self.values_f64.len() * 8,
            _ => 0,
        }
    }

    fn value_bytes(&self) -> Vec<u8> {
        match self.kind {
            2 => self.raw.clone().unwrap_or_default(),
            3 => self.values_u16.iter().flat_map(|v| v.to_le_bytes()).collect(),
            4 => self.values_u32.iter().flat_map(|v| v.to_le_bytes()).collect(),
            12 => self.values_f64.iter().flat_map(|v| v.to_le_bytes()).collect(),
            _ => Vec::new(),
        }
    }
}
