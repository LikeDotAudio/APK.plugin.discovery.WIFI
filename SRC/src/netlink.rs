// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Generic netlink, by hand, on libc — the wire nl80211 rides.
//!
//! Owns: the socket, the message frame (`nlmsghdr` + `genlmsghdr`), the
//! attribute TLVs both ways, and the one family lookup (`CTRL_CMD_GETFAMILY`).
//! Must not: know any nl80211 attribute — that is `nl80211.rs`.
//!
//! WHY NO CRATE. The engine workspace builds `--locked` and every crate is a
//! lockfile entry in every image; the few hundred lines below are the whole
//! of what reading nl80211 needs, and the parser is a pure function over bytes
//! that the tests feed captured vectors.
//!
//! A REPLY NEVER HANGS THE AGENT. `SO_RCVTIMEO` bounds every read, so a kernel
//! that never answers (or a family that is not there) is an error after
//! [`RECV_TIMEOUT`], not a stalled sweep.

use std::time::Duration;

pub const NLMSG_HDRLEN: usize = 16;
pub const GENL_HDRLEN: usize = 4;
pub const NLA_HDRLEN: usize = 4;

pub const NLMSG_ERROR: u16 = 2;
pub const NLMSG_DONE: u16 = 3;
pub const NLM_F_REQUEST: u16 = 0x1;
pub const NLM_F_MULTI: u16 = 0x2;
pub const NLM_F_ACK: u16 = 0x4;
pub const NLM_F_DUMP: u16 = 0x300;

pub const GENL_ID_CTRL: u16 = 0x10;
pub const CTRL_CMD_GETFAMILY: u8 = 3;
pub const CTRL_ATTR_FAMILY_ID: u16 = 1;
pub const CTRL_ATTR_FAMILY_NAME: u16 = 2;

/// The type bits of `nla_type`; the top two are NESTED and NET_BYTEORDER.
const NLA_TYPE_MASK: u16 = 0x3fff;

/// The longest any one read may wait.
pub const RECV_TIMEOUT: Duration = Duration::from_secs(5);

/// A scan dump of a busy floor is a few hundred KiB, in many messages; one
/// read returns at most one datagram, which the kernel sizes to fit 32 KiB.
const RECV_BUFFER: usize = 64 * 1024;

const fn align4(n: usize) -> usize {
    (n + 3) & !3
}

// ------------------------------------------------------------------ attrs

/// One attribute, borrowed from the message it came in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Attr<'a> {
    pub kind: u16,
    pub data: &'a [u8],
}

impl<'a> Attr<'a> {
    pub fn u8(&self) -> Option<u8> {
        self.data.first().copied()
    }
    pub fn u16(&self) -> Option<u16> {
        self.data.get(..2).map(|b| u16::from_ne_bytes([b[0], b[1]]))
    }
    pub fn u32(&self) -> Option<u32> {
        self.data.get(..4).map(|b| u32::from_ne_bytes([b[0], b[1], b[2], b[3]]))
    }
    pub fn i32(&self) -> Option<i32> {
        self.u32().map(|v| v as i32)
    }
    pub fn u64(&self) -> Option<u64> {
        self.data.get(..8).map(|b| u64::from_ne_bytes(b.try_into().unwrap_or([0; 8])))
    }
    /// A NUL-terminated (or not) string, lossy.
    pub fn string(&self) -> String {
        let end = self.data.iter().position(|&b| b == 0).unwrap_or(self.data.len());
        String::from_utf8_lossy(&self.data[..end]).into_owned()
    }
    /// The attributes nested inside this one.
    pub fn nested(&self) -> Attrs<'a> {
        Attrs::new(self.data)
    }
}

/// An iterator over a run of attributes. A truncated or malformed tail ends
/// the run rather than panicking: the kernel never sends one, a fuzzer does.
#[derive(Debug, Clone)]
pub struct Attrs<'a> {
    rest: &'a [u8],
}

impl<'a> Attrs<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Attrs { rest: bytes }
    }
    /// The first attribute of `kind`, if any.
    pub fn find(&self, kind: u16) -> Option<Attr<'a>> {
        Iterator::find(&mut self.clone(), |a: &Attr<'a>| a.kind == kind)
    }
}

impl<'a> Iterator for Attrs<'a> {
    type Item = Attr<'a>;
    fn next(&mut self) -> Option<Attr<'a>> {
        if self.rest.len() < NLA_HDRLEN {
            return None;
        }
        let len = u16::from_ne_bytes([self.rest[0], self.rest[1]]) as usize;
        let kind = u16::from_ne_bytes([self.rest[2], self.rest[3]]) & NLA_TYPE_MASK;
        if len < NLA_HDRLEN || len > self.rest.len() {
            self.rest = &[];
            return None;
        }
        let data = &self.rest[NLA_HDRLEN..len];
        self.rest = self.rest.get(align4(len)..).unwrap_or(&[]);
        Some(Attr { kind, data })
    }
}

/// Attributes being written: TLVs, each padded to four bytes.
#[derive(Debug, Default, Clone)]
pub struct AttrWriter {
    pub bytes: Vec<u8>,
}

impl AttrWriter {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn put(&mut self, kind: u16, data: &[u8]) -> &mut Self {
        let len = NLA_HDRLEN + data.len();
        self.bytes.extend_from_slice(&(len as u16).to_ne_bytes());
        self.bytes.extend_from_slice(&kind.to_ne_bytes());
        self.bytes.extend_from_slice(data);
        self.bytes.resize(align4(self.bytes.len()), 0);
        self
    }
    pub fn put_u32(&mut self, kind: u16, v: u32) -> &mut Self {
        self.put(kind, &v.to_ne_bytes())
    }
    pub fn put_str(&mut self, kind: u16, s: &str) -> &mut Self {
        let mut z = s.as_bytes().to_vec();
        z.push(0);
        self.put(kind, &z)
    }
    pub fn put_flag(&mut self, kind: u16) -> &mut Self {
        self.put(kind, &[])
    }
    /// A nested attribute holding what `inner` wrote.
    pub fn put_nested(&mut self, kind: u16, inner: &AttrWriter) -> &mut Self {
        self.put(kind | 0x8000, &inner.bytes)
    }
}

// --------------------------------------------------------------- messages

/// One generic netlink message, parsed: the command and its attributes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenlMessage {
    pub cmd: u8,
    pub attrs: Vec<u8>,
}

impl GenlMessage {
    pub fn attrs(&self) -> Attrs<'_> {
        Attrs::new(&self.attrs)
    }
}

/// What one datagram said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    Message(GenlMessage),
    /// `NLMSG_ERROR` with a code: 0 is the ACK, negative is an errno.
    Ack(i32),
    Done,
}

/// Frame a request: `nlmsghdr`, `genlmsghdr`, attributes.
pub fn frame(family: u16, flags: u16, seq: u32, cmd: u8, version: u8, attrs: &AttrWriter) -> Vec<u8> {
    let len = NLMSG_HDRLEN + GENL_HDRLEN + attrs.bytes.len();
    let mut out = Vec::with_capacity(len);
    out.extend_from_slice(&(len as u32).to_ne_bytes());
    out.extend_from_slice(&family.to_ne_bytes());
    out.extend_from_slice(&flags.to_ne_bytes());
    out.extend_from_slice(&seq.to_ne_bytes());
    out.extend_from_slice(&0u32.to_ne_bytes());
    out.push(cmd);
    out.push(version);
    out.extend_from_slice(&0u16.to_ne_bytes());
    out.extend_from_slice(&attrs.bytes);
    out
}

/// Split one datagram into its messages. Only messages carrying `seq` are
/// kept — anything else on the socket is a stale reply to an earlier request.
pub fn parse_datagram(buf: &[u8], seq: u32) -> Result<Vec<Part>, String> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + NLMSG_HDRLEN <= buf.len() {
        let h = &buf[at..];
        let len = u32::from_ne_bytes([h[0], h[1], h[2], h[3]]) as usize;
        let kind = u16::from_ne_bytes([h[4], h[5]]);
        let msg_seq = u32::from_ne_bytes([h[8], h[9], h[10], h[11]]);
        if len < NLMSG_HDRLEN || at + len > buf.len() {
            return Err(format!("netlink message length {len} at {at} overruns a {}-byte datagram", buf.len()));
        }
        let body = &h[NLMSG_HDRLEN..len];
        at += align4(len);
        if msg_seq != seq {
            continue;
        }
        match kind {
            NLMSG_DONE => out.push(Part::Done),
            NLMSG_ERROR => {
                let code = body.get(..4).map(|b| i32::from_ne_bytes([b[0], b[1], b[2], b[3]])).unwrap_or(-libc::EPROTO);
                out.push(Part::Ack(code));
            }
            _ if body.len() >= GENL_HDRLEN => {
                out.push(Part::Message(GenlMessage { cmd: body[0], attrs: body[GENL_HDRLEN..].to_vec() }));
            }
            _ => {}
        }
    }
    Ok(out)
}

/// The errno's own words: `Operation not permitted (EPERM)`.
pub fn errno_text(code: i32) -> String {
    let name = match code {
        libc::EPERM => "EPERM",
        libc::ENOENT => "ENOENT",
        libc::EBUSY => "EBUSY",
        libc::ENODEV => "ENODEV",
        libc::EINVAL => "EINVAL",
        libc::EOPNOTSUPP => "EOPNOTSUPP",
        libc::ENETDOWN => "ENETDOWN",
        libc::ENOLINK => "ENOLINK",
        libc::EAGAIN => "EAGAIN",
        _ => "errno",
    };
    format!("{} ({name} {code})", std::io::Error::from_raw_os_error(code))
}

// ----------------------------------------------------------------- socket

/// An error from the kernel or the socket, with the errno kept so a caller
/// can tell "not permitted" from "busy" from "gone".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NlError {
    pub errno: i32,
    pub what: String,
}

impl std::fmt::Display for NlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.what, errno_text(self.errno))
    }
}

/// A bound `NETLINK_GENERIC` socket, closed on drop.
pub struct GenlSocket {
    fd: libc::c_int,
    seq: u32,
}

impl Drop for GenlSocket {
    fn drop(&mut self) {
        // SAFETY: fd is ours and closed exactly once.
        unsafe { libc::close(self.fd) };
    }
}

fn last_errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(libc::EIO)
}

impl GenlSocket {
    pub fn open() -> Result<Self, NlError> {
        // SAFETY: plain socket(2)/bind(2)/setsockopt(2) on a fresh fd with
        // correctly sized, zeroed structs.
        unsafe {
            let fd = libc::socket(libc::AF_NETLINK, libc::SOCK_RAW | libc::SOCK_CLOEXEC, libc::NETLINK_GENERIC);
            if fd < 0 {
                return Err(NlError { errno: last_errno(), what: "socket(AF_NETLINK, NETLINK_GENERIC)".into() });
            }
            let sock = GenlSocket { fd, seq: std::process::id().wrapping_mul(7919) };
            let mut addr: libc::sockaddr_nl = std::mem::zeroed();
            addr.nl_family = libc::AF_NETLINK as libc::sa_family_t;
            if libc::bind(fd, &addr as *const _ as *const libc::sockaddr, std::mem::size_of::<libc::sockaddr_nl>() as u32) < 0 {
                return Err(NlError { errno: last_errno(), what: "bind(netlink)".into() });
            }
            let tv = libc::timeval { tv_sec: RECV_TIMEOUT.as_secs() as libc::time_t, tv_usec: 0 };
            libc::setsockopt(
                fd,
                libc::SOL_SOCKET,
                libc::SO_RCVTIMEO,
                &tv as *const _ as *const libc::c_void,
                std::mem::size_of::<libc::timeval>() as u32,
            );
            let size: libc::c_int = 1 << 20;
            libc::setsockopt(
                fd,
                libc::SOL_SOCKET,
                libc::SO_RCVBUF,
                &size as *const _ as *const libc::c_void,
                std::mem::size_of::<libc::c_int>() as u32,
            );
            Ok(sock)
        }
    }

    fn send(&mut self, bytes: &[u8]) -> Result<(), NlError> {
        let mut to: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
        to.nl_family = libc::AF_NETLINK as libc::sa_family_t;
        // SAFETY: bytes outlives the call; `to` is a valid sockaddr_nl.
        let n = unsafe {
            libc::sendto(
                self.fd,
                bytes.as_ptr() as *const libc::c_void,
                bytes.len(),
                0,
                &to as *const _ as *const libc::sockaddr,
                std::mem::size_of::<libc::sockaddr_nl>() as u32,
            )
        };
        if n < 0 {
            return Err(NlError { errno: last_errno(), what: "sendto(netlink)".into() });
        }
        Ok(())
    }

    fn recv(&mut self, buf: &mut [u8]) -> Result<usize, NlError> {
        // SAFETY: buf is a valid, writable slice of its own length.
        let n = unsafe { libc::recv(self.fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len(), 0) };
        if n < 0 {
            let errno = last_errno();
            let what = if errno == libc::EAGAIN || errno == libc::EWOULDBLOCK { "no reply within 5 s" } else { "recv(netlink)" };
            return Err(NlError { errno, what: what.into() });
        }
        Ok(n as usize)
    }

    /// Send one request and collect every message of its reply: one message
    /// and an ACK for a plain request, many and a DONE for a dump.
    pub fn request(&mut self, family: u16, cmd: u8, flags: u16, attrs: &AttrWriter) -> Result<Vec<GenlMessage>, NlError> {
        self.seq = self.seq.wrapping_add(1);
        let seq = self.seq;
        let dump = flags & NLM_F_DUMP == NLM_F_DUMP;
        let flags = NLM_F_REQUEST | NLM_F_ACK | flags;
        self.send(&frame(family, flags, seq, cmd, 1, attrs))?;
        let mut buf = vec![0u8; RECV_BUFFER];
        let mut out = Vec::new();
        loop {
            let n = self.recv(&mut buf)?;
            let parts = parse_datagram(&buf[..n], seq).map_err(|what| NlError { errno: libc::EPROTO, what })?;
            for part in parts {
                match part {
                    Part::Message(m) => out.push(m),
                    Part::Done => return Ok(out),
                    Part::Ack(0) if !dump => return Ok(out),
                    Part::Ack(0) => {}
                    Part::Ack(code) => {
                        return Err(NlError { errno: -code, what: format!("netlink command {cmd}") });
                    }
                }
            }
        }
    }

    /// The numeric id the kernel gave a generic family (`nl80211`), or why not.
    pub fn family_id(&mut self, name: &str) -> Result<u16, NlError> {
        let mut attrs = AttrWriter::new();
        attrs.put_str(CTRL_ATTR_FAMILY_NAME, name);
        let replies = self.request(GENL_ID_CTRL, CTRL_CMD_GETFAMILY, 0, &attrs).map_err(|mut e| {
            e.what = format!("generic netlink family {name:?}");
            e
        })?;
        replies
            .iter()
            .find_map(|m| m.attrs().find(CTRL_ATTR_FAMILY_ID).and_then(|a| a.u16()))
            .ok_or(NlError { errno: libc::ENOENT, what: format!("family {name:?} answered with no id") })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attributes_round_trip_with_padding() {
        let mut w = AttrWriter::new();
        w.put_u32(3, 7).put_str(4, "wlp2s0").put(6, &[1, 2, 3, 4, 5, 6]).put_flag(9);
        let attrs: Vec<Attr> = Attrs::new(&w.bytes).collect();
        assert_eq!(attrs.len(), 4);
        assert_eq!(attrs[0].u32(), Some(7));
        assert_eq!(attrs[1].string(), "wlp2s0");
        assert_eq!(attrs[2].data, &[1, 2, 3, 4, 5, 6]);
        assert_eq!(attrs[3].data.len(), 0);
        assert_eq!(w.bytes.len() % 4, 0);
    }

    #[test]
    fn nested_attributes_lose_the_nested_flag_in_their_type() {
        let mut inner = AttrWriter::new();
        inner.put_u32(1, 42);
        let mut outer = AttrWriter::new();
        outer.put_nested(47, &inner);
        let a = Attrs::new(&outer.bytes).next().unwrap();
        assert_eq!(a.kind, 47);
        assert_eq!(a.nested().find(1).and_then(|x| x.u32()), Some(42));
    }

    #[test]
    fn a_truncated_attribute_ends_the_run_without_panicking() {
        // Claims 12 bytes, carries 6.
        let bytes = [12u16.to_ne_bytes(), 1u16.to_ne_bytes()].concat();
        let bytes = [bytes, vec![0, 0]].concat();
        assert_eq!(Attrs::new(&bytes).count(), 0);
        assert_eq!(Attrs::new(&[1, 2]).count(), 0);
    }

    #[test]
    fn a_datagram_splits_into_message_ack_and_done_for_its_own_sequence_only() {
        let mut a = AttrWriter::new();
        a.put_u32(3, 5);
        let mut buf = frame(0x1c, NLM_F_MULTI, 9, 7, 1, &a);
        buf.extend(frame(0x1c, NLM_F_MULTI, 8, 7, 1, &a)); // someone else's
        // NLMSG_DONE, seq 9
        let mut done = vec![0u8; NLMSG_HDRLEN + 4];
        done[..4].copy_from_slice(&((NLMSG_HDRLEN + 4) as u32).to_ne_bytes());
        done[4..6].copy_from_slice(&NLMSG_DONE.to_ne_bytes());
        done[8..12].copy_from_slice(&9u32.to_ne_bytes());
        buf.extend(&done);
        // NLMSG_ERROR -EPERM, seq 9
        let mut err = vec![0u8; NLMSG_HDRLEN + 4];
        err[..4].copy_from_slice(&((NLMSG_HDRLEN + 4) as u32).to_ne_bytes());
        err[4..6].copy_from_slice(&NLMSG_ERROR.to_ne_bytes());
        err[8..12].copy_from_slice(&9u32.to_ne_bytes());
        err[16..20].copy_from_slice(&(-libc::EPERM).to_ne_bytes());
        buf.extend(&err);
        let parts = parse_datagram(&buf, 9).unwrap();
        assert_eq!(parts.len(), 3);
        match &parts[0] {
            Part::Message(m) => {
                assert_eq!(m.cmd, 7);
                assert_eq!(m.attrs().find(3).and_then(|x| x.u32()), Some(5));
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(parts[1], Part::Done);
        assert_eq!(parts[2], Part::Ack(-libc::EPERM));
    }

    #[test]
    fn an_overrunning_length_is_an_error_not_a_panic() {
        let mut buf = vec![0u8; NLMSG_HDRLEN];
        buf[..4].copy_from_slice(&999u32.to_ne_bytes());
        assert!(parse_datagram(&buf, 0).is_err());
    }

    #[test]
    fn errno_text_names_the_errno() {
        assert!(errno_text(libc::EPERM).contains("EPERM"));
    }
}
