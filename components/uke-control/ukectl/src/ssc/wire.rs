// SPDX-License-Identifier: MIT
// Bounds and field IDs follow the existing Uke SSC client and its pinned definitions.

use std::fmt::Write as _;

pub(super) const LIMIT: usize = 16_384;
pub(super) const LOOKUP: Uid = Uid(0xabab_abab_abab_abab, 0xabab_abab_abab_abab);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Uid(pub u64, pub u64);

pub(super) fn valid_type(name: &str) -> bool {
    ["", "accel", "gyro", "mag", "ambient_light", "ambient_light_back", "ambient_light_back_strm",
        "rgb", "cct_front", "cct_front_strm", "proximity", "sar", "hall", "oem_hall", "flicker", "sensor_temperature",
        "rotv", "geomag_rv", "game_rv", "gravity", "linear_accel", "tilt", "motion_detect", "pedometer"].contains(&name)
}

pub(super) fn require(value: bool, error: &'static str) -> Result<(), String> {
    if value { Ok(()) } else { Err(error.into()) }
}

fn add(out: &mut Vec<u8>, index: u8, data: &[u8]) {
    assert!(index < 16 && data.len() < 128);
    out.extend([index << 3 | 2, data.len() as u8]);
    out.extend(data);
}

pub(super) fn lookup(name: &str) -> Result<Vec<u8>, String> {
    require(valid_type(name), "Unsupported discovery data type")?;
    let mut value = Vec::new();
    add(&mut value, 1, name.as_bytes());
    value.extend([0x10, 0, 0x18, 0]);
    Ok(client(LOOKUP, 512, &value, false))
}

pub(super) fn client(uid: Uid, message: u32, payload: &[u8], batch: bool) -> Vec<u8> {
    let mut standard = Vec::new();
    if batch { add(&mut standard, 1, &[8, 0xa0, 0x86, 6]); }
    add(&mut standard, 2, payload);
    let mut sensor = vec![9];
    sensor.extend(uid.0.to_le_bytes());
    sensor.push(0x11);
    sensor.extend(uid.1.to_le_bytes());
    let mut client = Vec::new();
    add(&mut client, 1, &sensor);
    client.push(0x15);
    client.extend(message.to_le_bytes());
    add(&mut client, 3, &[8, 1, 0x10, 1]);
    add(&mut client, 4, &standard);
    let mut packet = vec![0, 1, 0, 0x20, 0];
    packet.extend(((client.len() + 5) as u16).to_le_bytes());
    packet.push(1);
    packet.extend(((client.len() + 2) as u16).to_le_bytes());
    packet.extend((client.len() as u16).to_le_bytes());
    packet.extend(client);
    packet
}

pub(super) fn little(data: &[u8]) -> u64 {
    data.iter().enumerate().fold(0, |result, (index, byte)| result | (u64::from(*byte) << (index * 8)))
}

fn integer(data: &[u8], at: &mut usize) -> Result<u64, String> {
    let mut value = 0;
    for shift in (0..=63).step_by(7) {
        let byte = *data.get(*at).ok_or("Truncated protobuf integer")?;
        *at += 1;
        require(shift != 63 || byte <= 1, "Overflowing protobuf integer")?;
        value |= u64::from(byte & 127) << shift;
        if byte < 128 { return Ok(value); }
    }
    Err("Overflowing protobuf integer".into())
}

struct Field<'a> { id: u32, kind: u8, data: &'a [u8] }

fn fields(data: &[u8]) -> Result<Vec<Field<'_>>, String> {
    require(data.len() <= LIMIT, "Oversized protobuf message")?;
    let mut parsed = Vec::new();
    let mut at = 0;
    while at < data.len() {
        let key = u32::try_from(integer(data, &mut at)?).map_err(|_| "Invalid protobuf field tag")?;
        require(key >= 8, "Invalid protobuf field tag")?;
        let kind = (key & 7) as u8;
        let mut start = at;
        let end = match kind {
            0 => { integer(data, &mut at)?; at }
            1 => start + 8,
            2 => {
                let size = usize::try_from(integer(data, &mut at)?).map_err(|_| "Truncated protobuf field")?;
                start = at;
                start.checked_add(size).ok_or("Truncated protobuf field")?
            }
            5 => start + 4,
            _ => return Err("Unsupported protobuf wire type".into()),
        };
        let part = data.get(start..end).ok_or("Truncated protobuf field")?;
        at = end;
        parsed.push(Field { id: key >> 3, kind, data: part });
    }
    Ok(parsed)
}

fn one<'a>(items: &[Field<'a>], id: u32, kind: u8) -> Result<&'a [u8], String> {
    let mut found = items.iter().filter(|field| field.id == id);
    let value = found.next().ok_or("Missing protobuf field")?;
    require(value.kind == kind && found.next().is_none(), "Duplicate or wrongly typed protobuf field")?;
    Ok(value.data)
}

fn uid(data: &[u8]) -> Result<Uid, String> {
    let sensor = fields(data)?;
    Ok(Uid(little(one(&sensor, 1, 1)?), little(one(&sensor, 2, 1)?)))
}

pub(super) struct Event<'a> { pub id: u64, stamp: u64, data: &'a [u8] }

pub(super) fn events(data: &[u8], sensor: Option<Uid>) -> Result<Vec<Event<'_>>, String> {
    let root = fields(data)?;
    if let Some(sensor) = sensor { require(uid(one(&root, 1, 2)?)? == sensor, "Foreign event sensor")?; }
    root.iter().filter(|field| field.id == 2).map(|event| {
        require(event.kind == 2, "Invalid SSC client event")?;
        let frame = fields(event.data)?;
        let id = little(one(&frame, 1, 5)?);
        require(id != 130, "SSC returned a sensor error event")?;
        Ok(Event { id, stamp: little(one(&frame, 2, 1)?), data: one(&frame, 3, 2)? })
    }).collect()
}

pub(super) fn found(data: &[u8], name: &str) -> Result<Vec<Uid>, String> {
    let mut result = Vec::new();
    let mut witnessed = false;
    for event in events(data, Some(LOOKUP))?.iter().filter(|event| event.id == 768) {
        let received = fields(event.data)?;
        require(one(&received, 1, 2)? == name.as_bytes(), "Foreign lookup data type")?;
        witnessed = true;
        for record in received.iter().filter(|field| field.id == 2) {
            require(record.kind == 2, "Invalid discovered SUID")?;
            let sensor = uid(record.data)?;
            require(result.len() < 32 && !result.contains(&sensor), "Too many or duplicate discovered SUIDs")?;
            result.push(sensor);
        }
    }
    require(witnessed, "No matching SUID discovery event")?;
    Ok(result)
}

pub(super) fn attributes(data: &[u8], sensor: Uid, full: bool) -> Result<String, String> {
    let mut descriptions = ["not returned".to_string(), "not returned".into(), "not returned".into(), "not returned".into()];
    let mut seen = [false; 4];
    let mut received = false;
    let mut raw = String::new();
    for event in events(data, Some(sensor))?.iter().filter(|event| event.id == 128) {
        received = true;
        for attribute in fields(event.data)?.iter().filter(|field| field.id == 1) {
            require(attribute.kind == 2, "Invalid sensor attribute")?;
            let detail = fields(attribute.data)?;
            let id = integer(one(&detail, 1, 0)?, &mut 0)?;
            if full {
                let _ = write!(raw, "\nattribute_id={id} protobuf_hex=");
                for byte in one(&detail, 2, 2)? { let _ = write!(raw, "{byte:02x}"); }
            }
            let Some(slot) = [0, 2, 3, 21].into_iter().position(|key| key == id) else { continue };
            require(!seen[slot], "Duplicate metadata attribute")?;
            seen[slot] = true;
            let many = fields(one(&detail, 2, 2)?)?;
            let single = fields(one(&many, 1, 2)?)?;
            descriptions[slot] = if slot < 2 {
                let data = one(&single, 2, 2)?;
                let text = data.strip_suffix(&[0]).unwrap_or(data);
                require(text.len() <= 128 && text.iter().all(|byte| (32..127).contains(byte)), "Invalid metadata string")?;
                String::from_utf8_lossy(text).into_owned()
            } else {
                let value = integer(one(&single, 5, 0)?, &mut 0)?;
                require(value <= 1, "Invalid metadata boolean")?;
                (value == 1).to_string()
            };
        }
    }
    require(received, "No matching attribute event")?;
    let [name, kind, available, physical] = descriptions;
    Ok(format!("name={name}; type={kind}; available={available}; physical={physical}{raw}"))
}

pub(super) struct Sample { pub ticks: u64, pub status: u64, pub values: Vec<f32> }

pub(super) fn samples(data: &[u8], sensor: Uid, dimensions: usize) -> Result<Vec<Sample>, String> {
    let mut result: Vec<Sample> = Vec::new();
    for event in events(data, Some(sensor))?.iter().filter(|event| event.id == 1025) {
        let payload = fields(event.data)?;
        let status = integer(one(&payload, 2, 0)?, &mut 0)?;
        require(status <= 3 && event.stamp != 0 && result.len() < 32 && result.last().is_none_or(|old| event.stamp > old.ticks),
            "Invalid, excessive or unordered sample metadata")?;
        let mut values = Vec::new();
        for value in payload.iter().filter(|field| field.id == 1) {
            require(matches!(value.kind, 2 | 5) && value.data.len() % 4 == 0, "Invalid sample float")?;
            for number in value.data.chunks_exact(4) {
                let number = f32::from_bits(little(number) as u32);
                require(number.is_finite() && values.len() < if dimensions == 0 { 16 } else { dimensions }, "Invalid sample value or dimension")?;
                values.push(number);
            }
        }
        require(!values.is_empty() && (dimensions == 0 || values.len() == dimensions), "Incomplete sample vector")?;
        result.push(Sample { ticks: event.stamp, status, values });
    }
    require(!result.is_empty(), "No standard sensor samples")?;
    Ok(result)
}

pub(super) fn tlvs(packet: &[u8]) -> Result<Vec<(u8, &[u8])>, String> {
    require((7..=LIMIT).contains(&packet.len()) && little(&packet[5..7]) as usize == packet.len() - 7, "Invalid QMI packet length")?;
    let mut result = Vec::new();
    let mut at = 7;
    while at < packet.len() {
        let field = packet.get(at..at + 3).ok_or("Truncated QMI TLV header")?;
        let width = little(&field[1..]) as usize;
        at += 3;
        let data = packet.get(at..at + width).ok_or("Truncated QMI TLV value")?;
        result.push((field[0], data));
        at += width;
    }
    Ok(result)
}

pub(super) fn tlv<'a>(items: &[(u8, &'a [u8])], id: u8) -> Result<&'a [u8], String> {
    let mut found = items.iter().filter(|(key, _)| *key == id);
    let (_, data) = found.next().ok_or("Missing QMI TLV")?;
    require(found.next().is_none(), "Duplicate QMI TLV")?;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_pinned_qmi_lookup_and_rejects_malformed_frames() {
        let expected = [
            0,1,0,0x20,0,0x33,0, 1,0x30,0,0x2e,0, 0x0a,0x12,0x09,0xab,0xab,0xab,0xab,0xab,0xab,0xab,0xab,
            0x11,0xab,0xab,0xab,0xab,0xab,0xab,0xab,0xab, 0x15,0,2,0,0, 0x1a,4,8,1,0x10,1,
            0x22,0x0d,0x12,0x0b,0x0a,5,b'a',b'c',b'c',b'e',b'l',0x10,0,0x18,0,
        ];
        assert_eq!(lookup("accel").unwrap(), expected);
        assert!(lookup("factory_test").is_err());
        assert!(tlvs(&expected).is_ok());
        for end in 0..expected.len() { assert!(tlvs(&expected[..end]).is_err()); }
        assert!(fields(&[0x0a, 5, 1]).is_err());
        assert!(fields(&[8,255,255,255,255,255,255,255,255,255,2]).is_err());
        assert!(one(&fields(&[8,1,8,2]).unwrap(), 1, 0).is_err());
    }

    #[test]
    fn keeps_metadata_and_samples_bound_to_the_requested_sensor() {
        let uid = [9,1,0,0,0,0,0,0,0,0x11,2,0,0,0,0,0,0,0];
        let mut root = Vec::new();
        add(&mut root, 1, &uid);
        let mut attrs = vec![0x0d,128,0,0,0,0x11,1,0,0,0,0,0,0,0];
        add(&mut attrs, 3, &[0x0a,15,8,2,0x12,11,0x0a,9,0x12,7,b'v',b'i',b'r',b't',b'u',b'a',b'l']);
        let mut report = root.clone();
        add(&mut report, 2, &attrs);
        let parsed = attributes(&report, Uid(1, 2), true).unwrap();
        assert!(parsed.starts_with("name=not returned; type=virtual;"));
        assert!(parsed.ends_with("\nattribute_id=2 protobuf_hex=0a0912077669727475616c"));
        assert!(attributes(&report, Uid(2, 1), false).is_err());

        let packet = |values: [f32; 3]| {
            let mut sample = Vec::new();
            let readings = values.iter().flat_map(|value| value.to_le_bytes()).collect::<Vec<_>>();
            add(&mut sample, 1, &readings);
            sample.extend([0x10, 3]);
            let mut event = vec![0x0d,1,4,0,0,0x11,1,0,0,0,0,0,0,0];
            add(&mut event, 3, &sample);
            let mut report = root.clone();
            add(&mut report, 2, &event);
            report
        };
        let values = [1.0, -2.5, 3.0];
        let report = packet(values);
        let accepted = samples(&report, Uid(1, 2), 3).unwrap();
        assert_eq!(accepted[0].values, values);
        assert!(samples(&report, Uid(1, 3), 3).is_err());
        assert!(samples(&report, Uid(1, 2), 2).is_err());
        assert!(samples(&packet([f32::NAN, -2.5, 3.0]), Uid(1, 2), 3).is_err());
    }
}
