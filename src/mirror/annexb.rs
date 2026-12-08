//! From AirPlay's H.264 framing to Annex B, the form the Media Foundation decoder reads:
//! each NAL unit behind a start code instead of a length.

use crate::Result;

const START_CODE: [u8; 4] = [0, 0, 0, 1];
const BAD_CONFIG: &str = "Malformed codec settings (SPS/PPS)";

/// Replace each 4-byte NAL length prefix with a start code, in place.
///
/// Parameters:
///     Mandatory:
///         - payload (&mut [u8]): A decrypted frame.
/// Errors:
///     The lengths do not add up to the payload, which happens when the key is wrong.
pub fn toAnnexB(payload: &mut [u8]) -> Result<()> {
    let mut position = 0;
    while position + 4 <= payload.len() {
        let length = u32::from_be_bytes([
            payload[position],
            payload[position + 1],
            payload[position + 2],
            payload[position + 3],
        ]) as usize;
        payload[position..position + 4].copy_from_slice(&START_CODE);
        position += 4 + length;
    }
    if position != payload.len() {
        return Err("Frame lengths do not add up; the decryption key may be wrong".into());
    }

    Ok(())
}

/// Turn an avcC record into Annex B: each SPS and PPS behind a start code.
///
/// Parameters:
///     Mandatory:
///         - config (&[u8]): 5 bytes of profile data, the SPS count (low 5 bits) and the
///           SPSs, then the PPS count and the PPSs, each with a 2-byte big-endian length.
/// Returns:
///     Vec<u8>: e.g. 00 00 00 01 <SPS> 00 00 00 01 <PPS>.
/// Errors:
///     A length runs past the end of the record.
pub fn parameterSets(config: &[u8]) -> Result<Vec<u8>> {
    let mut annexB = Vec::with_capacity(config.len() + 8);
    let mut position = 5;

    for countMask in [0x1F, 0xFF] {
        let count = config.get(position).ok_or(BAD_CONFIG)? & countMask;
        position += 1;
        for _ in 0..count {
            let lengthBytes = config.get(position..position + 2).ok_or(BAD_CONFIG)?;
            let length = usize::from(u16::from_be_bytes([lengthBytes[0], lengthBytes[1]]));
            let unit = config
                .get(position + 2..position + 2 + length)
                .ok_or(BAD_CONFIG)?;
            annexB.extend_from_slice(&START_CODE);
            annexB.extend_from_slice(unit);
            position += 2 + length;
        }
    }

    Ok(annexB)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengthPrefixesBecomeStartCodes() {
        let mut payload = vec![0, 0, 0, 2, 0x65, 0xAA, 0, 0, 0, 1, 0x41];
        toAnnexB(&mut payload).unwrap();
        assert_eq!(payload, [0, 0, 0, 1, 0x65, 0xAA, 0, 0, 0, 1, 0x41]);
    }

    #[test]
    fn garbledLengthsAreRejected() {
        let mut payload = vec![0x7F, 0, 0, 0, 0x65];
        assert!(toAnnexB(&mut payload).is_err());
    }

    #[test]
    fn avcRecordBecomesAnnexB() {
        let config = [
            1, 0x64, 0, 0x28, 0xFF, 0xE1, 0, 3, 0x67, 0x64, 0x28, 1, 0, 2, 0x68, 0xEE,
        ];
        assert_eq!(
            parameterSets(&config).unwrap(),
            [0, 0, 0, 1, 0x67, 0x64, 0x28, 0, 0, 0, 1, 0x68, 0xEE]
        );
        assert!(parameterSets(&config[..10]).is_err());
    }
}
