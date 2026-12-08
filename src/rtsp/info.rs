//! GET /info: what the receiver is and can do. The display size and frame rate come from
//! the settings, so a change applies from the iPad's next connection.

use plist::{Dictionary, Value};

use super::Session;
use super::message::{Reply, dictionary};
use crate::bonjour::{self, FEATURES, MODEL, SOURCE_VERSION};
use crate::{Result, settings};

impl Session {
    /// GET /info: the receiver's details, or only its TXT records when asked for them.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - body (&[u8]): Empty, or a plist whose "qualifier" lists "txtAirPlay".
    /// Errors:
    ///     The reply cannot be encoded.
    pub(super) fn info(&self, body: &[u8]) -> Result<Reply> {
        let receiver = &self.receiver;
        let asksForRecords = plist::from_bytes::<Dictionary>(body)
            .ok()
            .and_then(|request| request.get("qualifier")?.as_array().cloned())
            .is_some_and(|qualifiers| {
                qualifiers
                    .iter()
                    .any(|each| each.as_string() == Some("txtAirPlay"))
            });
        if asksForRecords {
            return Reply::plist(dictionary([
                (
                    "txtAirPlay",
                    Value::Data(bonjour::encodeRecords(&bonjour::airPlayRecords(receiver))),
                ),
                (
                    "txtRAOP",
                    Value::Data(bonjour::encodeRecords(&bonjour::raopRecords(receiver))),
                ),
            ]));
        }

        let settings = settings::current();
        let (width, height) = settings
            .size
            .unwrap_or((receiver.screenWidth, receiver.screenHeight));
        let display = dictionary([
            ("uuid", receiver.pairingId.clone().into()),
            ("width", u64::from(width).into()),
            ("height", u64::from(height).into()),
            ("widthPixels", u64::from(width).into()),
            ("heightPixels", u64::from(height).into()),
            ("widthPhysical", 0u64.into()),
            ("heightPhysical", 0u64.into()),
            // Seconds per frame, as the Apple TV sends it (1/60), not frames per second.
            ("refreshRate", (1.0 / f64::from(settings.maxFps)).into()),
            ("maxFPS", u64::from(settings.maxFps).into()),
            ("rotation", false.into()),
            ("overscanned", false.into()),
            ("features", 14u64.into()),
        ]);
        let audioFormats = [100u64, 101].map(|kind| {
            Value::Dictionary(dictionary([
                ("type", kind.into()),
                ("audioInputFormats", 67_108_860u64.into()),
                ("audioOutputFormats", 67_108_860u64.into()),
            ]))
        });
        let audioLatencies = [100u64, 101].map(|kind| {
            Value::Dictionary(dictionary([
                ("type", kind.into()),
                ("audioType", "default".into()),
                ("inputLatencyMicros", false.into()),
            ]))
        });

        Reply::plist(dictionary([
            ("deviceID", receiver.deviceId.clone().into()),
            ("macAddress", receiver.deviceId.clone().into()),
            ("name", receiver.name.clone().into()),
            ("model", MODEL.into()),
            ("sourceVersion", SOURCE_VERSION.into()),
            ("features", FEATURES.into()),
            ("statusFlags", 68u64.into()),
            ("vv", 2u64.into()),
            ("pi", receiver.pairingId.clone().into()),
            (
                "pk",
                Value::Data(receiver.signingKey.verifying_key().to_bytes().to_vec()),
            ),
            ("keepAliveLowPower", true.into()),
            ("keepAliveSendStatsAsBody", true.into()),
            ("displays", Value::Array(vec![Value::Dictionary(display)])),
            ("audioFormats", Value::Array(audioFormats.to_vec())),
            ("audioLatencies", Value::Array(audioLatencies.to_vec())),
        ]))
    }
}

#[cfg(test)]
mod tests {
    use super::super::testSession;
    use super::*;

    /// /info answers with a binary plist that carries the feature bits, display size and
    /// frame rate, from the default settings.
    #[test]
    fn infoDescribesTheReceiver() {
        let session = testSession();
        let reply = session.info(&[]).unwrap();
        let info: Dictionary = plist::from_bytes(&reply.body).unwrap();
        assert_eq!(
            info.get("features").and_then(Value::as_unsigned_integer),
            Some(FEATURES)
        );
        let display = info["displays"].as_array().unwrap()[0]
            .as_dictionary()
            .unwrap();
        assert_eq!(display["width"].as_unsigned_integer(), Some(1920));
        assert_eq!(display["refreshRate"].as_real(), Some(1.0 / 120.0));
        assert_eq!(display["maxFPS"].as_unsigned_integer(), Some(120));
    }
}
