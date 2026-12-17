//! BER encoding of the LDAP requests this extension sends, and decoding of the answers.

use std::io::Read;

const BIND_REQUEST: u8 = 0x60;
pub const BIND_RESPONSE: u8 = 0x61;
const SEARCH_REQUEST: u8 = 0x63;
pub const SEARCH_ENTRY: u8 = 0x64;
pub const SEARCH_DONE: u8 = 0x65;
const UNBIND_REQUEST: u8 = 0x42;
const EXTENDED_REQUEST: u8 = 0x77;
pub const EXTENDED_RESPONSE: u8 = 0x78;
const STARTTLS_OID: &str = "1.3.6.1.4.1.1466.20037";
/// Largest message accepted from a server.
const MAX_LENGTH: usize = 16 << 20;

/// A TLV element with a definite length, short or long form.
pub fn tlv(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    if content.len() < 0x80 {
        out.push(content.len() as u8);
    } else {
        let bytes = content.len().to_be_bytes();
        let digits = &bytes[bytes.iter().position(|&b| b != 0).unwrap_or(bytes.len() - 1)..];
        out.push(0x80 | digits.len() as u8);
        out.extend_from_slice(digits);
    }
    out.extend_from_slice(content);
    out
}

/// An INTEGER or ENUMERATED holding a non-negative value, in its shortest form.
pub fn number(tag: u8, value: u32) -> Vec<u8> {
    let mut digits = value.to_be_bytes().to_vec();
    while digits.len() > 1 && digits[0] == 0 && digits[1] < 0x80 {
        digits.remove(0);
    }
    if digits[0] >= 0x80 {
        digits.insert(0, 0);
    }
    tlv(tag, &digits)
}

pub fn bind_request(id: u32, dn: &str, password: &str) -> Vec<u8> {
    let op = tlv(BIND_REQUEST, &[number(0x02, 3), tlv(0x04, dn.as_bytes()), tlv(0x80, password.as_bytes())].concat());
    envelope(id, &op)
}

/// A search for the entries' names and one attribute (`1.1` for none), at most two of them.
pub fn search_request(id: u32, base: &str, scope: u32, filter: &[u8], attr: &str) -> Vec<u8> {
    let op = tlv(
        SEARCH_REQUEST,
        &[
            tlv(0x04, base.as_bytes()),
            number(0x0a, scope),
            number(0x0a, 0),
            number(0x02, 2),
            number(0x02, 0),
            tlv(0x01, &[0]),
            filter.to_vec(),
            tlv(0x30, &tlv(0x04, attr.as_bytes())),
        ]
        .concat(),
    );
    envelope(id, &op)
}

/// The StartTLS ExtendedRequest, RFC 4511 §4.14.1.
pub fn starttls_request(id: u32) -> Vec<u8> {
    envelope(id, &tlv(EXTENDED_REQUEST, &tlv(0x80, STARTTLS_OID.as_bytes())))
}

pub fn unbind(id: u32) -> Vec<u8> {
    envelope(id, &tlv(UNBIND_REQUEST, &[]))
}

fn envelope(id: u32, op: &[u8]) -> Vec<u8> {
    tlv(0x30, &[number(0x02, id), op.to_vec()].concat())
}

/// The first element of `input`: its tag, its content and the bytes after it.
pub fn split(input: &[u8]) -> Result<(u8, &[u8], &[u8]), String> {
    let (&tag, rest) = input.split_first().ok_or("truncated LDAP message")?;
    let (&first, mut rest) = rest.split_first().ok_or("truncated LDAP message")?;
    let len = if first < 0x80 {
        first as usize
    } else {
        let count = (first & 0x7f) as usize;
        if count == 0 || count > 4 || rest.len() < count {
            return Err("bad BER length".into());
        }
        let len = rest[..count].iter().fold(0, |len, &b| len << 8 | b as usize);
        rest = &rest[count..];
        len
    };
    if rest.len() < len {
        return Err("truncated LDAP message".into());
    }
    Ok((tag, &rest[..len], &rest[len..]))
}

/// Reads one whole element from a stream.
pub fn read_element(io: &mut impl Read) -> Result<Vec<u8>, String> {
    let mut head = [0u8; 2];
    io.read_exact(&mut head).map_err(|e| e.to_string())?;
    let mut out = head.to_vec();
    let len = if head[1] < 0x80 {
        head[1] as usize
    } else {
        let mut digits = vec![0u8; (head[1] & 0x7f) as usize];
        if digits.is_empty() || digits.len() > 4 {
            return Err("bad BER length".into());
        }
        io.read_exact(&mut digits).map_err(|e| e.to_string())?;
        out.extend_from_slice(&digits);
        digits.iter().fold(0, |len, &b| len << 8 | b as usize)
    };
    if len > MAX_LENGTH {
        return Err("LDAP message too large".into());
    }
    let start = out.len();
    out.resize(start + len, 0);
    io.read_exact(&mut out[start..]).map_err(|e| e.to_string())?;
    Ok(out)
}

/// The message id, tag and content of the protocol operation of an LDAPMessage.
pub fn parse_message(bytes: &[u8]) -> Result<(i64, u8, &[u8]), String> {
    let (body, _) = element(bytes, 0x30)?;
    let (id, rest) = element(body, 0x02)?;
    let (tag, op, _) = split(rest)?;
    Ok((int(id), tag, op))
}

/// The result code opening an LDAPResult (BindResponse, SearchResultDone).
pub fn result_code(op: &[u8]) -> Result<i64, String> {
    element(op, 0x0a).map(|(code, _)| int(code))
}

/// The DN of a SearchResultEntry and the first value of its (single) requested attribute, if the entry has one.
pub fn entry(op: &[u8]) -> Result<(String, Option<String>), String> {
    let (name, rest) = element(op, 0x04)?;
    let (attributes, _) = element(rest, 0x30)?;
    let value = if attributes.is_empty() {
        None
    } else {
        let (attribute, _) = element(attributes, 0x30)?;
        let (_, values) = element(attribute, 0x04)?;
        let (set, _) = element(values, 0x31)?;
        if set.is_empty() { None } else { Some(utf8(element(set, 0x04)?.0)?) }
    };
    Ok((utf8(name)?, value))
}

fn utf8(bytes: &[u8]) -> Result<String, String> {
    String::from_utf8(bytes.to_vec()).map_err(|e| e.to_string())
}

/// The content of the element with tag `want` leading `input`, and the bytes after it.
fn element(input: &[u8], want: u8) -> Result<(&[u8], &[u8]), String> {
    let (tag, content, rest) = split(input)?;
    if tag == want { Ok((content, rest)) } else { Err(format!("unexpected BER tag {tag:#04x}")) }
}

/// A two's complement integer, big-endian.
fn int(bytes: &[u8]) -> i64 {
    let sign = if bytes.first().is_some_and(|b| b & 0x80 != 0) { -1 } else { 0 };
    bytes.iter().fold(sign, |acc, &b| acc << 8 | b as i64)
}

/// Escapes a value for a filter (RFC 4515).
pub fn escape(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '*' => out.push_str(r"\2a"),
            '(' => out.push_str(r"\28"),
            ')' => out.push_str(r"\29"),
            '\\' => out.push_str(r"\5c"),
            '\0' => out.push_str(r"\00"),
            c => out.push(c),
        }
    }
    out
}

/// Encodes an RFC 4515 filter, such as `(&(objectClass=person)(uid=a*))`, as BER.
pub fn filter(text: &str) -> Result<Vec<u8>, String> {
    let mut parser = Filter { text: text.as_bytes(), pos: 0 };
    let encoded = parser.filter()?;
    if parser.pos == text.len() { Ok(encoded) } else { Err(format!("unexpected text at {} in filter", parser.pos)) }
}

struct Filter<'a> {
    text: &'a [u8],
    pos: usize,
}

impl Filter<'_> {
    fn eat(&mut self, byte: u8) -> Result<(), String> {
        if self.text.get(self.pos) == Some(&byte) {
            self.pos += 1;
            Ok(())
        } else {
            Err(format!("'{}' expected at {} in filter", byte as char, self.pos))
        }
    }

    fn filter(&mut self) -> Result<Vec<u8>, String> {
        self.eat(b'(')?;
        let encoded = match self.text.get(self.pos).copied() {
            Some(b'&') => {
                self.pos += 1;
                tlv(0xa0, &self.list()?)
            }
            Some(b'|') => {
                self.pos += 1;
                tlv(0xa1, &self.list()?)
            }
            Some(b'!') => {
                self.pos += 1;
                tlv(0xa2, &self.filter()?)
            }
            _ => self.item()?,
        };
        self.eat(b')')?;
        Ok(encoded)
    }

    fn list(&mut self) -> Result<Vec<u8>, String> {
        let mut encoded = Vec::new();
        while self.text.get(self.pos) == Some(&b'(') {
            encoded.extend(self.filter()?);
        }
        if encoded.is_empty() { Err("empty filter list".into()) } else { Ok(encoded) }
    }

    /// An assertion: equality, presence, substrings, or `>=` and `<=`.
    fn item(&mut self) -> Result<Vec<u8>, String> {
        let start = self.pos;
        while self.text.get(self.pos).is_some_and(|&b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.') {
            self.pos += 1;
        }
        let name = &self.text[start..self.pos];
        if name.is_empty() {
            return Err(format!("attribute expected at {start} in filter"));
        }
        let (op, width) = match &self.text[self.pos..] {
            [b'>', b'=', ..] => (0xa5, 2),
            [b'<', b'=', ..] => (0xa6, 2),
            [b'=', ..] => (0xa3, 1),
            _ => return Err(format!("operator expected at {} in filter", self.pos)),
        };
        self.pos += width;
        let end = self.text[self.pos..].iter().position(|&b| b == b')').map_or(self.text.len(), |n| self.pos + n);
        let parts = split_value(&self.text[self.pos..end])?;
        self.pos = end;
        let attr = tlv(0x04, name);
        Ok(match (op, parts.as_slice()) {
            (0xa3, [value]) => tlv(0xa3, &[attr, tlv(0x04, value)].concat()),
            (0xa3, [a, b]) if a.is_empty() && b.is_empty() => tlv(0x87, name),
            (0xa3, [first, middle @ .., last]) => {
                let mut subs = Vec::new();
                if !first.is_empty() {
                    subs.extend(tlv(0x80, first));
                }
                for part in middle {
                    subs.extend(tlv(0x81, part));
                }
                if !last.is_empty() {
                    subs.extend(tlv(0x82, last));
                }
                tlv(0xa4, &[attr, tlv(0x30, &subs)].concat())
            }
            (_, [value]) => tlv(op, &[attr, tlv(0x04, value)].concat()),
            _ => return Err("'*' is only allowed in equality".into()),
        })
    }
}

/// The value's parts between its unescaped `*`s, each unescaped.
fn split_value(raw: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    let mut parts = Vec::new();
    let mut part = Vec::new();
    let mut bytes = raw.iter().copied();
    while let Some(byte) = bytes.next() {
        match byte {
            b'*' => parts.push(std::mem::take(&mut part)),
            b'\\' => match (bytes.next().and_then(hex), bytes.next().and_then(hex)) {
                (Some(high), Some(low)) => part.push(high << 4 | low),
                _ => return Err("bad escape in filter value".into()),
            },
            byte => part.push(byte),
        }
    }
    parts.push(part);
    Ok(parts)
}

fn hex(byte: u8) -> Option<u8> {
    (byte as char).to_digit(16).map(|digit| digit as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bind_request_bytes() {
        // Message 1, version 3, DN "cn=a", simple password "pw": BindRequest 60 0d, LDAPMessage 30 12.
        assert_eq!(
            bind_request(1, "cn=a", "pw"),
            [0x30, 0x12, 0x02, 0x01, 0x01, 0x60, 0x0d, 0x02, 0x01, 0x03, 0x04, 0x04, 0x63, 0x6e, 0x3d, 0x61, 0x80, 0x02, 0x70, 0x77]
        );
    }

    #[test]
    fn filters_encode() {
        // (uid=jean): equalityMatch a3 0b; (x=*): present 87; (!...) a2 wraps it.
        assert_eq!(filter("(uid=jean)").unwrap(), [0xa3, 0x0b, 0x04, 0x03, 0x75, 0x69, 0x64, 0x04, 0x04, 0x6a, 0x65, 0x61, 0x6e]);
        // and a0 26 = objectClass=person (a3 15) + uid=a*b (substring a4 0d: initial 80, final 82).
        assert_eq!(
            filter("(&(objectClass=person)(uid=a*b))").unwrap(),
            [
                0xa0, 0x26, 0xa3, 0x15, 0x04, 0x0b, 0x6f, 0x62, 0x6a, 0x65, 0x63, 0x74, 0x43, 0x6c, 0x61, 0x73, 0x73, 0x04, 0x06, 0x70,
                0x65, 0x72, 0x73, 0x6f, 0x6e, 0xa4, 0x0d, 0x04, 0x03, 0x75, 0x69, 0x64, 0x30, 0x06, 0x80, 0x01, 0x61, 0x82, 0x01, 0x62
            ]
        );
        assert_eq!(filter("(!(x=*))").unwrap(), [0xa2, 0x03, 0x87, 0x01, 0x78]);
    }

    #[test]
    fn values_are_escaped_and_unescaped() {
        assert_eq!(escape("a*(b)\\"), r"a\2a\28b\29\5c");
        assert_eq!(filter(r"(cn=a\2ab)").unwrap(), [0xa3, 0x09, 0x04, 0x02, 0x63, 0x6e, 0x04, 0x03, 0x61, 0x2a, 0x62]);
        assert!(filter("(cn=a\\zz)").is_err());
    }

    #[test]
    fn long_lengths_round_trip() {
        let element = tlv(0x04, &[7; 200]);
        assert_eq!(element[..3], [0x04, 0x81, 200]);
        assert_eq!(read_element(&mut &element[..]).unwrap(), element);
        assert_eq!(split(&element).unwrap().1.len(), 200);
    }

    #[test]
    fn bind_responses_decode() {
        let ok = [0x30, 0x0c, 0x02, 0x01, 0x01, 0x61, 0x07, 0x0a, 0x01, 0x00, 0x04, 0x00, 0x04, 0x00];
        let (id, tag, op) = parse_message(&ok).unwrap();
        assert_eq!((id, tag, result_code(op).unwrap()), (1, BIND_RESPONSE, 0));
        let denied = [0x30, 0x0c, 0x02, 0x01, 0x01, 0x61, 0x07, 0x0a, 0x01, 0x31, 0x04, 0x00, 0x04, 0x00];
        let (_, _, op) = parse_message(&denied).unwrap();
        assert_eq!(result_code(op).unwrap(), 49);
    }

    #[test]
    fn extended_responses_decode() {
        // StartTLS answers: resultCode 0 (success), then 2 (protocolError), in message 1.
        let ok = [0x30, 0x0c, 0x02, 0x01, 0x01, 0x78, 0x07, 0x0a, 0x01, 0x00, 0x04, 0x00, 0x04, 0x00];
        let (id, tag, op) = parse_message(&ok).unwrap();
        assert_eq!((id, tag, result_code(op).unwrap()), (1, EXTENDED_RESPONSE, 0));
        let refused = [0x30, 0x0c, 0x02, 0x01, 0x01, 0x78, 0x07, 0x0a, 0x01, 0x02, 0x04, 0x00, 0x04, 0x00];
        let (_, _, op) = parse_message(&refused).unwrap();
        assert_eq!(result_code(op).unwrap(), 2);
    }

    #[test]
    fn starttls_request_bytes() {
        // Message 1, ExtendedRequest 77 18: requestName 80 16 with the StartTLS OID (RFC 4511 §4.14.1).
        assert_eq!(
            starttls_request(1),
            [
                0x30, 0x1d, 0x02, 0x01, 0x01, 0x77, 0x18, 0x80, 0x16, 0x31, 0x2e, 0x33, 0x2e, 0x36, 0x2e, 0x31, 0x2e, 0x34, 0x2e,
                0x31, 0x2e, 0x31, 0x34, 0x36, 0x36, 0x2e, 0x32, 0x30, 0x30, 0x33, 0x37
            ]
        );
    }

    #[test]
    fn search_entries_name_the_entry() {
        let entry_bytes = [0x30, 0x0d, 0x02, 0x01, 0x02, 0x64, 0x08, 0x04, 0x04, 0x63, 0x6e, 0x3d, 0x61, 0x30, 0x00];
        let (id, tag, op) = parse_message(&entry_bytes).unwrap();
        assert_eq!((id, tag), (2, SEARCH_ENTRY));
        assert_eq!(entry(op).unwrap(), ("cn=a".to_string(), None));
    }

    #[test]
    fn search_entries_carry_the_requested_attribute() {
        let attribute = tlv(0x30, &[tlv(0x04, b"uid"), tlv(0x31, &tlv(0x04, b"jean"))].concat());
        let op = tlv(SEARCH_ENTRY, &[tlv(0x04, b"uid=jean,ou=people"), tlv(0x30, &attribute)].concat());
        let bytes = envelope(2, &op);
        let (id, tag, body) = parse_message(&bytes).unwrap();
        assert_eq!((id, tag), (2, SEARCH_ENTRY));
        assert_eq!(entry(body).unwrap(), ("uid=jean,ou=people".to_string(), Some("jean".to_string())));
    }
}
