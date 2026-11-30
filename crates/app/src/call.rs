//! What a page asks for. `crates/app/bridge/pack.ts` writes it.

use anyhow::{Context, Result, anyhow, bail};
use serde::de::DeserializeOwned;
use serde_json::Value;

#[derive(Debug, PartialEq)]
pub struct Call {
    pub channel: String,
    args: Vec<Argument>,
}

#[derive(Debug, PartialEq)]
enum Argument {
    Plain(Value),
    Bytes(Vec<u8>),
}

#[derive(serde::Deserialize)]
struct Header {
    channel: String,
    args: Vec<Value>,
}

impl Call {
    /// One without arguments, as the app makes of itself.
    pub fn nothing(channel: &str) -> Self {
        Self {
            channel: channel.to_owned(),
            args: Vec::new(),
        }
    }

    pub fn unpack(message: &[u8]) -> Result<Self> {
        let (size, rest) = message
            .split_first_chunk::<4>()
            .context("the call is cut short")?;
        let size = u32::from_le_bytes(*size) as usize;
        let (header, mut bytes) = rest
            .split_at_checked(size)
            .context("the call is cut short")?;
        let header: Header = serde_json::from_slice(header).context("the call is malformed")?;
        let mut args = Vec::with_capacity(header.args.len());
        for value in header.args {
            match value["$bytes"].as_u64() {
                None => args.push(Argument::Plain(value)),
                Some(length) => {
                    let (blob, rest) = bytes
                        .split_at_checked(length as usize)
                        .context("the call is cut short")?;
                    args.push(Argument::Bytes(blob.to_vec()));
                    bytes = rest;
                }
            }
        }
        if !bytes.is_empty() {
            bail!("the call is too long");
        }
        Ok(Self {
            channel: header.channel,
            args,
        })
    }

    /// The argument at `index`, which must be there and be what is wanted.
    pub fn get<T: DeserializeOwned>(&self, index: usize) -> Result<T> {
        let value = match self.args.get(index) {
            Some(Argument::Plain(value)) => value.clone(),
            Some(Argument::Bytes(_)) => bail!("{}: argument {index} is bytes", self.channel),
            None => Value::Null,
        };
        serde_json::from_value(value)
            .map_err(|error| anyhow!("{}: argument {index}: {error}", self.channel))
    }

    pub fn bytes(&self, index: usize) -> Result<&[u8]> {
        match self.args.get(index) {
            Some(Argument::Bytes(bytes)) => Ok(bytes),
            _ => bail!("{}: argument {index} is not bytes", self.channel),
        }
    }

    pub fn is_bytes(&self, index: usize) -> bool {
        matches!(self.args.get(index), Some(Argument::Bytes(_)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn packed(header: &Value, bytes: &[u8]) -> Vec<u8> {
        let header = header.to_string();
        let mut message = (header.len() as u32).to_le_bytes().to_vec();
        message.extend(header.as_bytes());
        message.extend(bytes);
        message
    }

    #[test]
    fn plain_and_binary_arguments_come_out_as_they_went_in() {
        let header =
            json!({ "channel": "a:b", "args": [{ "$bytes": 2 }, "x", { "$bytes": 1 }, null] });
        let call = Call::unpack(&packed(&header, &[1, 2, 3])).unwrap();
        assert_eq!(call.channel, "a:b");
        assert_eq!(call.bytes(0).unwrap(), [1, 2]);
        assert_eq!(call.get::<String>(1).unwrap(), "x");
        assert_eq!(call.bytes(2).unwrap(), [3]);
        assert_eq!(call.get::<Option<String>>(3).unwrap(), None);
        // Arguments a page leaves out are null, as they are in JavaScript.
        assert_eq!(call.get::<Option<String>>(9).unwrap(), None);
        assert!(call.get::<String>(9).is_err());
        assert!(call.bytes(1).is_err() && call.get::<String>(0).is_err());
    }

    #[test]
    fn malformed_calls_are_refused() {
        let header = json!({ "channel": "a", "args": [{ "$bytes": 2 }] });
        for message in [
            vec![],
            vec![1, 2],
            vec![255, 0, 0, 0, b'{'],
            packed(&json!({ "args": [] }), &[]),
            packed(&header, &[1]),
            packed(&header, &[1, 2, 3]),
        ] {
            assert!(Call::unpack(&message).is_err(), "{message:?}");
        }
    }
}
