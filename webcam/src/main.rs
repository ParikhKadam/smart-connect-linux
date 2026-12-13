//! smartconnect-webcam: the phone's camera as a Linux webcam (the Smart Connect "Webcam" tile,
//! service 3). Protocol write-up: `evidence-2026-10-20/webcam-spec.md`.
//!
//! smartconnectd relays the svc 3 signalling over its control socket (`watch` / `send`). The media
//! never touches the daemon: the phone opens a WebRTC session straight to this process
//! (H.264 over DTLS-SRTP/UDP), which decodes it with GStreamer and writes the frames to a
//! v4l2loopback device, or offers them as a PipeWire camera node when no loopback device exists.
//!
//!   tile on the phone:  phone cmd 0 {isReply:0} → (daemon spawns `--answer`) → PC cmd 0 {isReply:1, port}
//!   start from the PC:  PC cmd 0 (no isReply) → phone cmd 0 {isReply:1} → PC cmd 1 {port}
//!   then:               phone cmd 1 {webRTCData: offer} → PC cmd 17 answer; cmd 18 ICE both ways;
//!                       PC cmd 13 heartbeat every 10 s (the phone gives up after 30 s of silence);
//!                       cmd 2 = stop (either side).

mod output;
mod proto;

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, Write};
use std::net::Ipv4Addr;
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use gst::prelude::*;
use serde_json::{Value, json};

use output::Output;
use proto::Phone;

const USAGE: &str = "usage: smartconnect-webcam [--start | --stop | --check [--json] | --test-pattern [SECONDS]
                           | --switch-camera | --torch | --zoom N | --cameras]
                           [--output auto|v4l2|pipewire|none] [--device /dev/videoN] [--size WxH]
                           [--quality low|medium|high|max]
  --start (default)  ask the phone to start its camera and serve it as a webcam until stopped
                     (Ctrl+C, --stop, or Stop on the phone)
  --answer           answer the phone's own request (its Webcam tile); smartconnectd runs this
  --stop             stop the running webcam session
  --check            show where frames would go and how to set up v4l2loopback (--json for JSON)
  --test-pattern [S] feed a test pattern to the output for S seconds (default 10), no phone needed
  --switch-camera    front <-> back camera        --torch     toggle the phone's light
  --zoom N           zoom level (0 = none)        --cameras   ask the phone for its camera state
  --output           auto (default): v4l2loopback when present, else PipeWire; none = decode only
  --quality          encoder bitrate the phone may use: low 1.5, medium 4, high 8 (default),
                     max 15 Mbit/s. The phone always sends 1280x720 at 30 fps in this mode.
                     Default from ~/.config/smartconnect-linux/webcam.json {\"quality\": \"high\"}
env: SMARTCONNECT_WEBCAM_OUTPUT, SMARTCONNECT_WEBCAM_DEVICE, SMARTCONNECT_WEBCAM_DECODER,
     SMARTCONNECT_WEBCAM_FORMAT (default YUY2)";

/// Prints a status line to stdout and flushes immediately so detached log files update live.
macro_rules! logln {
    ($($arg:tt)*) => {{
        println!($($arg)*);
        let _ = std::io::stdout().flush();
    }};
}

/// The phone gives up after 60 s from the trigger to the stream; so do we.
const START_TIMEOUT: Duration = Duration::from_secs(60);
/// The phone tears the session down after 30 s without a heartbeat.
const HEARTBEAT_EVERY: Duration = Duration::from_secs(10);
const ICE_GRACE: Duration = Duration::from_secs(15);
const STATS_EVERY: Duration = Duration::from_secs(5);

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_: libc::c_int) {
    STOP.store(true, Ordering::SeqCst);
}

fn runtime_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

fn daemon_socket() -> PathBuf {
    runtime_dir().join("smartconnectd.sock")
}

// ---------------------------------------------------------------------------------------------
// smartconnectd control socket

struct Daemon {
    cmd: Mutex<UnixStream>,
}

impl Daemon {
    fn connect() -> Result<Arc<Self>> {
        let cmd = UnixStream::connect(daemon_socket()).context("is smartconnectd running?")?;
        let drain = cmd.try_clone()?;
        std::thread::spawn(move || {
            for line in BufReader::new(drain).lines().map_while(Result::ok) {
                if line.contains("\"ok\":false") {
                    eprintln!("daemon: {line}");
                }
            }
        });
        Ok(Arc::new(Daemon { cmd: Mutex::new(cmd) }))
    }

    fn send(&self, data: Value) {
        let cmd = data.get("cmd").and_then(Value::as_i64).unwrap_or(-1);
        let line = json!({ "cmd": "send", "service": proto::SERVICE, "data": data }).to_string() + "\n";
        match self.cmd.lock().unwrap().write_all(line.as_bytes()) {
            Ok(()) if cmd != proto::CMD_HEARTBEAT => logln!("-> svc 3 cmd {cmd}"),
            Ok(()) => {}
            Err(e) => eprintln!("daemon write failed: {e}"),
        }
    }
}

/// One `send` through the daemon, returning its reply line.
fn send_once(data: Value) -> Result<Value> {
    let mut s = UnixStream::connect(daemon_socket()).context("is smartconnectd running?")?;
    s.write_all(format!("{}\n", json!({ "cmd": "send", "service": proto::SERVICE, "data": data })).as_bytes())?;
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line)?;
    Ok(serde_json::from_str(&line)?)
}

enum Ev {
    Phone(Value),
    DaemonGone,
}

/// Streams the phone's svc 3 payloads into `tx`.
fn watch(tx: mpsc::Sender<Ev>) -> Result<()> {
    let watch = UnixStream::connect(daemon_socket()).context("is smartconnectd running?")?;
    (&watch).write_all(format!("{}\n", json!({ "cmd": "watch", "services": [proto::SERVICE] })).as_bytes())?;
    let mut reader = BufReader::new(watch);
    let mut first = String::new();
    reader.read_line(&mut first)?; // {"ok":true,"message":"watching"}: from here on nothing is missed
    if !first.contains("\"ok\":true") {
        bail!("daemon refused watch: {}", first.trim());
    }
    std::thread::spawn(move || {
        for line in reader.lines().map_while(Result::ok) {
            if let Ok(v) = serde_json::from_str::<Value>(&line)
                && v.get("service").and_then(Value::as_i64) == Some(proto::SERVICE)
            {
                let _ = tx.send(Ev::Phone(v["data"].clone()));
            }
        }
        let _ = tx.send(Ev::DaemonGone);
    });
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Single-instance lock ($XDG_RUNTIME_DIR/smartconnect-webcam.lock holds the pid; smartconnectd
// checks it before spawning an answerer).

fn lock_path() -> PathBuf {
    runtime_dir().join("smartconnect-webcam.lock")
}

fn try_lock() -> Result<Option<File>> {
    let mut f = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(lock_path())?;
    // SAFETY: flock on an fd we own.
    if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Ok(None);
    }
    f.set_len(0)?;
    f.rewind()?;
    write!(f, "{}", std::process::id())?;
    Ok(Some(f))
}

/// Pid of the running instance, if one holds the lock.
fn running_pid() -> Option<i32> {
    let mut f = File::open(lock_path()).ok()?;
    // SAFETY: flock on an fd we own; a shared lock fails while an instance holds its exclusive one.
    if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) } == 0 {
        return None;
    }
    let mut s = String::new();
    f.read_to_string(&mut s).ok()?;
    s.trim().parse().ok()
}

// ---------------------------------------------------------------------------------------------
// GStreamer output chain (shared by the phone stream and the test pattern)

fn pick_decoder() -> String {
    if let Ok(d) = std::env::var("SMARTCONNECT_WEBCAM_DECODER") {
        return d;
    }
    if gst::ElementFactory::find("vah264dec").is_some() { "vah264dec".into() } else { "avdec_h264".into() }
}

/// Raw video → fixed size/format/rate (the phone may rotate or change size; a v4l2loopback device
/// can't change format mid-stream) → leaky queue (a stalled consumer never blocks decoding) → sink.
fn output_chain(out: &Output, (w, h): (i32, i32)) -> String {
    let format = std::env::var("SMARTCONNECT_WEBCAM_FORMAT").unwrap_or_else(|_| "YUY2".into());
    let sink = match out {
        Output::V4l2 { device, .. } => format!("v4l2sink name=sink device={} sync=false", device.display()),
        // No buffer pool: PipeWire's pool only recycles buffers while some app reads the camera,
        // and an exhausted pool would stall the whole pipeline until then.
        Output::PipeWire => "pipewiresink name=sink mode=provide use-bufferpool=false sync=false client-name=smartconnect-webcam".into(),
        Output::Discard => "fakesink name=sink sync=false".into(),
    };
    format!(
        "videoconvert ! videoscale add-borders=true ! videorate ! \
         video/x-raw,format={format},width={w},height={h},framerate=30/1,pixel-aspect-ratio=1/1 ! \
         queue leaky=downstream max-size-buffers=2 max-size-bytes=0 max-size-time=0 ! {sink}"
    )
}

fn configure_sink(bin: &gst::Bin, out: &Output) {
    if *out == Output::PipeWire
        && let Some(sink) = bin.by_name("sink")
    {
        let props = gst::Structure::builder("props")
            .field("media.class", "Video/Source")
            .field("media.role", "Camera")
            .field("node.name", "smartconnect-webcam")
            .field("node.description", output::PIPEWIRE_DESCRIPTION)
            .build();
        sink.set_property("stream-properties", &props);
    }
}

/// Counts decoded frames on `pad` and remembers the latest size.
#[derive(Default)]
struct Stats {
    frames: AtomicU64,
    size: Mutex<Option<(i32, i32)>>,
    printed_frames: AtomicU64,
}

impl Stats {
    fn watch(self: &Arc<Self>, pad: &gst::Pad) {
        let s = self.clone();
        pad.add_probe(gst::PadProbeType::BUFFER | gst::PadProbeType::EVENT_DOWNSTREAM, move |_, info| {
            match &info.data {
                Some(gst::PadProbeData::Buffer(_)) => {
                    if s.frames.fetch_add(1, Ordering::Relaxed) == 0 {
                        logln!("first decoded frame");
                    }
                }
                Some(gst::PadProbeData::Event(ev)) => {
                    if let gst::EventView::Caps(c) = ev.view()
                        && let Some(st) = c.caps().structure(0)
                        && let (Ok(w), Ok(h)) = (st.get::<i32>("width"), st.get::<i32>("height"))
                    {
                        *s.size.lock().unwrap() = Some((w, h));
                    }
                }
                _ => {}
            }
            gst::PadProbeReturn::Ok
        });
    }

    fn line(&self, secs: f64) -> String {
        let total = self.frames.load(Ordering::Relaxed);
        let new = total - self.printed_frames.swap(total, Ordering::Relaxed);
        let size = self.size.lock().unwrap().map_or("?".into(), |(w, h)| format!("{w}x{h}"));
        format!("frames: {total} total, {:.1} fps, decoded size {size}", new as f64 / secs)
    }
}

// ---------------------------------------------------------------------------------------------
// One WebRTC session (webrtcbin answerer for the phone's H.264 track)

#[derive(Default)]
struct RtcState {
    mids: Vec<String>,
    answered: bool,
    pending_local: Vec<(u32, String)>,
    phone_ip: Option<Ipv4Addr>,
    session_id: i64,
    ice_bad_since: Option<Instant>,
}

struct Rtc {
    d: Arc<Daemon>,
    quality: proto::Quality,
    pipeline: gst::Pipeline,
    webrtc: gst::Element,
    st: Mutex<RtcState>,
    out: Output,
    size: (i32, i32),
    stats: Arc<Stats>,
}

impl Rtc {
    fn new(d: Arc<Daemon>, out: Output, size: (i32, i32), phone_ip: Option<Ipv4Addr>, quality: proto::Quality) -> Result<Arc<Self>> {
        let pipeline = gst::Pipeline::with_name("smartconnect-webcam");
        let webrtc = gst::ElementFactory::make("webrtcbin").property_from_str("bundle-policy", "max-bundle").build()?;
        pipeline.add(&webrtc)?;
        let rtc = Arc::new(Rtc {
            d,
            quality,
            pipeline: pipeline.clone(),
            webrtc: webrtc.clone(),
            st: Mutex::new(RtcState { phone_ip, ..Default::default() }),
            out,
            size,
            stats: Arc::default(),
        });
        let w = Arc::downgrade(&rtc);
        webrtc.connect("on-ice-candidate", false, move |args| {
            let (mline, cand) = (args[1].get::<u32>().ok()?, args[2].get::<String>().ok()?);
            let rtc = w.upgrade()?;
            let mut st = rtc.st.lock().unwrap();
            if !proto::keep_local_candidate(&cand, st.phone_ip) {
                return None;
            }
            if st.answered {
                drop(st);
                rtc.send_candidate(mline, &cand);
            } else {
                st.pending_local.push((mline, cand));
            }
            None
        });
        let w = Arc::downgrade(&rtc);
        webrtc.connect_notify(Some("ice-connection-state"), move |wb, _| {
            use gst_webrtc::WebRTCICEConnectionState as S;
            let state: S = wb.property("ice-connection-state");
            logln!("ICE: {state:?}");
            if let Some(rtc) = w.upgrade() {
                let bad = matches!(state, S::Failed | S::Disconnected | S::Closed);
                let mut st = rtc.st.lock().unwrap();
                st.ice_bad_since = if bad { st.ice_bad_since.or_else(|| Some(Instant::now())) } else { None };
            }
        });
        let w = Arc::downgrade(&rtc);
        webrtc.connect_pad_added(move |_, pad| {
            if pad.direction() != gst::PadDirection::Src {
                return;
            }
            // Runs on a streaming thread: never panic here.
            if let Some(rtc) = w.upgrade()
                && let Err(e) = rtc.attach(pad)
            {
                eprintln!("could not attach the decoder: {e:#}");
            }
        });
        pipeline.set_state(gst::State::Playing)?;
        Ok(rtc)
    }

    fn attach(&self, pad: &gst::Pad) -> Result<()> {
        let caps = pad.current_caps().map(|c| c.to_string()).unwrap_or_default();
        if !caps.contains("video") {
            logln!("ignoring non-video stream: {caps}");
            return Ok(());
        }
        logln!("video arriving: {caps}");
        let desc = format!(
            "queue ! rtph264depay ! h264parse ! {} name=dec ! {}",
            pick_decoder(),
            output_chain(&self.out, self.size)
        );
        let bin = gst::parse::bin_from_description(&desc, true)?;
        configure_sink(&bin, &self.out);
        let dec = bin.by_name("dec").context("no decoder")?;
        self.stats.watch(&dec.static_pad("src").context("decoder has no src pad")?);
        self.pipeline.add(&bin)?;
        pad.link(&bin.static_pad("sink").context("decoder bin has no sink pad")?)?;
        bin.sync_state_with_parent()?;
        logln!("writing frames to {}", self.out.describe());
        Ok(())
    }

    fn send_candidate(&self, mline: u32, candidate: &str) {
        let (mid, sid) = {
            let st = self.st.lock().unwrap();
            (st.mids.get(mline as usize).cloned().unwrap_or_else(|| mline.to_string()), st.session_id)
        };
        self.d.send(proto::candidate(sid, &mid, mline, candidate));
    }

    fn add_remote_candidate(&self, mline: u32, candidate: &str) {
        self.webrtc.emit_by_name::<()>("add-ice-candidate", &[&mline, &candidate]);
    }

    fn answer(&self, offer_sdp: &str) -> Result<()> {
        let offer_sdp = proto::h264_only(offer_sdp);
        self.st.lock().unwrap().mids = proto::mids(&offer_sdp);
        let sdp = gst_sdp::SDPMessage::parse_buffer(offer_sdp.as_bytes()).map_err(|_| anyhow!("bad offer SDP"))?;
        let offer = gst_webrtc::WebRTCSessionDescription::new(gst_webrtc::WebRTCSDPType::Offer, sdp);
        let p = gst::Promise::new();
        self.webrtc.emit_by_name::<()>("set-remote-description", &[&offer, &p]);
        p.wait();
        let p = gst::Promise::new();
        self.webrtc.emit_by_name::<()>("create-answer", &[&None::<gst::Structure>, &p]);
        p.wait();
        let reply = p.get_reply().context("webrtcbin gave no answer")?;
        let answer = reply.value("answer")?.get::<gst_webrtc::WebRTCSessionDescription>()?;
        let text = answer.sdp().as_text()?;
        if !text.contains("H264") {
            bail!("the answer has no H.264 (did the phone offer it?)");
        }
        self.webrtc.emit_by_name::<()>("set-local-description", &[&answer, &None::<gst::Promise>]);
        let sid = self.st.lock().unwrap().session_id;
        let (_, _, max) = self.quality.kbps();
        logln!("answer: {} bytes, H.264, quality {:?} (up to {max} kbit/s)", text.len(), self.quality);
        self.d.send(proto::answer(sid, &proto::with_bitrate(&text, self.quality)));
        let pending = {
            let mut st = self.st.lock().unwrap();
            st.answered = true;
            std::mem::take(&mut st.pending_local)
        };
        for (m, c) in pending {
            self.send_candidate(m, &c);
        }
        Ok(())
    }

    /// An error from the pipeline, if one was posted.
    fn bus_error(&self) -> Option<String> {
        let bus = self.pipeline.bus()?;
        while let Some(msg) = bus.pop_filtered(&[gst::MessageType::Error, gst::MessageType::Warning]) {
            match msg.view() {
                gst::MessageView::Error(e) => {
                    return Some(format!("{} ({:?})", e.error(), e.debug()));
                }
                gst::MessageView::Warning(w) => eprintln!("warning: {} ({:?})", w.error(), w.debug()),
                _ => {}
            }
        }
        None
    }

    fn ice_down_for(&self) -> Option<Duration> {
        self.st.lock().unwrap().ice_bad_since.map(|t| t.elapsed())
    }

    fn close(&self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

// ---------------------------------------------------------------------------------------------
// Session state machine

#[derive(Debug, PartialEq, Clone, Copy)]
enum Phase {
    /// We asked the phone (PC-initiated); waiting for its cmd 0 {isReply:1}.
    Requested,
    /// The phone was told to start; waiting for its cmd 1 with the WebRTC offer.
    Starting,
    Streaming,
}

enum Flow {
    Continue,
    Done(i32),
}

struct Session {
    d: Arc<Daemon>,
    out: Output,
    size: (i32, i32),
    phase: Phase,
    since: Instant,
    last_heartbeat: Instant,
    last_stats: Instant,
    rtc: Option<Arc<Rtc>>,
    early_remote: Vec<(u32, String)>,
    /// `o=` session id and version of the offer the current `rtc` answered.
    offer_origin: Option<(String, u64)>,
    quality: proto::Quality,
}

impl Session {
    fn new(d: Arc<Daemon>, out: Output, size: (i32, i32), phase: Phase, quality: proto::Quality) -> Self {
        let now = Instant::now();
        Session {
            d,
            out,
            size,
            phase,
            since: now,
            last_heartbeat: now,
            last_stats: now,
            rtc: None,
            early_remote: Vec::new(),
            offer_origin: None,
            quality,
        }
    }

    fn enter(&mut self, phase: Phase) {
        logln!("phase: {phase:?}");
        self.phase = phase;
        self.since = Instant::now();
    }

    fn on_phone(&mut self, msg: Phone) -> Flow {
        match msg {
            Phone::Handshake { is_reply: Some(1) } if self.phase == Phase::Requested => {
                logln!("the phone accepted; asking it to start");
                self.d.send(proto::start());
                self.enter(Phase::Starting);
            }
            Phone::Handshake { is_reply: Some(0) } if self.phase == Phase::Requested => {
                // Both sides asked at once: treat it as the phone's own request.
                self.d.send(proto::handshake_reply());
                self.enter(Phase::Starting);
            }
            Phone::Handshake { is_reply } => logln!("phone handshake (isReply {is_reply:?}) in {:?}; ignored", self.phase),
            Phone::Start { offer_sdp: Some(sdp), phone_ip } => {
                let ip = phone_ip.as_deref().and_then(|s| s.parse().ok());
                let origin = proto::sdp_origin(&sdp);
                let kind = match &self.rtc {
                    Some(_) => proto::classify_offer(self.offer_origin.as_ref(), origin.as_ref()),
                    None => proto::OfferKind::NewSession,
                };
                match kind {
                    // Answering the same offer twice makes the phone's peer connection fail (its
                    // signalling state is already stable) and it stops the webcam.
                    proto::OfferKind::Repeat => {
                        logln!("the phone re-sent its offer (camera switch?); keeping the session");
                        return Flow::Continue;
                    }
                    proto::OfferKind::Renegotiation => {
                        logln!("the phone renegotiated; answering on the same connection");
                        if let Some(rtc) = self.rtc.clone()
                            && let Err(e) = rtc.answer(&sdp)
                        {
                            eprintln!("renegotiation failed: {e:#}");
                            return self.finish("WebRTC renegotiation failed", true, 1);
                        }
                        self.offer_origin = origin;
                        return Flow::Continue;
                    }
                    proto::OfferKind::NewSession => {}
                }
                if let Some(old) = self.rtc.take() {
                    logln!("the phone started a new WebRTC session");
                    old.close();
                }
                match Rtc::new(self.d.clone(), self.out.clone(), self.size, ip, self.quality).and_then(|rtc| {
                    rtc.answer(&sdp)?;
                    Ok(rtc)
                }) {
                    Ok(rtc) => {
                        for (m, c) in self.early_remote.drain(..) {
                            rtc.add_remote_candidate(m, &c);
                        }
                        self.rtc = Some(rtc);
                        self.offer_origin = origin;
                        self.enter(Phase::Streaming);
                    }
                    Err(e) => {
                        eprintln!("WebRTC setup failed: {e:#}");
                        return self.finish("WebRTC setup failed", true, 1);
                    }
                }
            }
            Phone::Start { offer_sdp: None, .. } => {
                eprintln!("the phone started without a WebRTC offer (legacy SRTP mode is not supported)");
                return self.finish("no WebRTC offer", true, 1);
            }
            Phone::Candidate { session_id, mline, candidate, .. } => {
                match &self.rtc {
                    Some(rtc) => {
                        if let Some(sid) = session_id {
                            rtc.st.lock().unwrap().session_id = sid;
                        }
                        rtc.add_remote_candidate(mline, &candidate);
                    }
                    None => self.early_remote.push((mline, candidate)),
                }
            }
            Phone::Heartbeat => {}
            Phone::CameraState(v) => logln!("{}", proto::describe_camera_state(&v)),
            Phone::Stop => return self.finish("the phone stopped the webcam", false, 0),
            Phone::Error { code, about_cmd } => {
                eprintln!("phone error {code} (about cmd {about_cmd}): {}", proto::error_text(code));
                return self.finish("phone refused", false, 1);
            }
            Phone::Other(cmd) => logln!("phone svc 3 cmd {cmd} (unhandled)"),
        }
        Flow::Continue
    }

    fn tick(&mut self) -> Flow {
        if self.phase != Phase::Requested && self.last_heartbeat.elapsed() >= HEARTBEAT_EVERY {
            self.last_heartbeat = Instant::now();
            self.d.send(proto::heartbeat());
        }
        match self.phase {
            Phase::Requested if self.since.elapsed() > START_TIMEOUT => {
                eprintln!("the phone did not accept within 60 s (if its screen is locked, it asks for confirmation there)");
                return self.finish("no answer", true, 1);
            }
            Phase::Starting if self.since.elapsed() > START_TIMEOUT => {
                eprintln!("the phone did not start streaming within 60 s");
                return self.finish("no stream", true, 1);
            }
            _ => {}
        }
        if let Some(rtc) = self.rtc.clone() {
            if let Some(err) = rtc.bus_error() {
                eprintln!("pipeline error: {err}");
                return self.finish("pipeline error", true, 1);
            }
            if rtc.ice_down_for().is_some_and(|d| d > ICE_GRACE) {
                return self.finish("the WebRTC connection dropped", true, 1);
            }
            if self.last_stats.elapsed() >= STATS_EVERY {
                logln!("{}", rtc.stats.line(self.last_stats.elapsed().as_secs_f64()));
                self.last_stats = Instant::now();
            }
        }
        Flow::Continue
    }

    fn finish(&mut self, why: &str, tell_phone: bool, code: i32) -> Flow {
        logln!("stopping: {why}");
        if tell_phone {
            self.d.send(proto::stop());
        }
        if let Some(rtc) = self.rtc.take() {
            logln!("{}", rtc.stats.line(self.last_stats.elapsed().as_secs_f64().max(0.001)));
            rtc.close();
        }
        Flow::Done(code)
    }
}

fn run_session(answer_phone: bool, out: Output, size: (i32, i32), quality: proto::Quality) -> Result<i32> {
    let Some(_lock) = try_lock()? else {
        if answer_phone {
            logln!("a webcam session is already running; it answers the phone");
            return Ok(0);
        }
        bail!("a webcam session is already running (pid {:?}); stop it with --stop", running_pid());
    };
    gst::init()?;
    for e in ["webrtcbin", "rtph264depay", "h264parse", "videoconvert", "videoscale", "videorate"] {
        if gst::ElementFactory::find(e).is_none() {
            if answer_phone && let Ok(d) = Daemon::connect() {
                d.send(proto::error(proto::ERR_NO_DRIVER));
            }
            bail!("GStreamer element {e} is missing (install gst-plugins-good/bad)");
        }
    }
    let d = Daemon::connect()?;
    let (tx, rx) = mpsc::channel();
    watch(tx)?;
    // SAFETY: the handler only stores to an atomic.
    unsafe {
        libc::signal(libc::SIGINT, on_signal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGTERM, on_signal as *const () as libc::sighandler_t);
    }
    logln!("output: {}", out.describe());
    if out == Output::PipeWire {
        logln!("(no v4l2loopback device; run with --check for the setup commands)");
    }
    let mut s = if answer_phone {
        logln!("answering the phone's webcam request");
        d.send(proto::handshake_reply());
        Session::new(d, out, size, Phase::Starting, quality)
    } else {
        logln!("asking the phone to start its camera");
        d.send(proto::pc_request());
        Session::new(d, out, size, Phase::Requested, quality)
    };
    loop {
        let flow = if STOP.load(Ordering::SeqCst) {
            s.finish("interrupted", true, 0)
        } else {
            Flow::Continue
        };
        if let Flow::Done(code) = flow {
            std::thread::sleep(Duration::from_millis(200));
            return Ok(code);
        }
        let flow = match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(Ev::Phone(data)) => match proto::parse(&data) {
                Some(m) => s.on_phone(m),
                None => Flow::Continue,
            },
            Ok(Ev::DaemonGone) => s.finish("smartconnectd closed the connection", false, 1),
            Err(mpsc::RecvTimeoutError::Timeout) => Flow::Continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => s.finish("watch ended", false, 1),
        };
        if let Flow::Done(code) = flow {
            // Let the daemon forward a final cmd 2 before the socket closes.
            std::thread::sleep(Duration::from_millis(200));
            return Ok(code);
        }
        if let Flow::Done(code) = s.tick() {
            std::thread::sleep(Duration::from_millis(200));
            return Ok(code);
        }
    }
}

fn test_pattern(out: Output, size: (i32, i32), secs: u64) -> Result<i32> {
    gst::init()?;
    logln!("test pattern → {} for {secs} s", out.describe());
    let desc = format!(
        "videotestsrc is-live=true pattern=smpte ! video/x-raw,width=1280,height=720,framerate=30/1 ! identity name=dec ! {}",
        output_chain(&out, size)
    );
    let pipeline = gst::parse::launch(&desc)?.downcast::<gst::Pipeline>().map_err(|_| anyhow!("not a pipeline"))?;
    configure_sink(pipeline.upcast_ref(), &out);
    let stats = Arc::new(Stats::default());
    stats.watch(&pipeline.by_name("dec").context("no identity")?.static_pad("src").context("no pad")?);
    pipeline.set_state(gst::State::Playing)?;
    let bus = pipeline.bus().context("no bus")?;
    let start = Instant::now();
    let mut last = Instant::now();
    let mut code = 0;
    while start.elapsed() < Duration::from_secs(secs) {
        if let Some(msg) = bus.timed_pop_filtered(gst::ClockTime::from_mseconds(200), &[gst::MessageType::Error])
            && let gst::MessageView::Error(e) = msg.view()
        {
            eprintln!("pipeline error: {} ({:?})", e.error(), e.debug());
            code = 1;
            break;
        }
        if last.elapsed() >= STATS_EVERY {
            logln!("{}", stats.line(last.elapsed().as_secs_f64()));
            last = Instant::now();
        }
    }
    logln!("{}", stats.line(last.elapsed().as_secs_f64().max(0.001)));
    pipeline.set_state(gst::State::Null)?;
    Ok(code)
}

const CHECK_ELEMENTS: [&str; 7] = ["webrtcbin", "nicesrc", "rtph264depay", "h264parse", "avdec_h264", "v4l2sink", "pipewiresink"];

fn check(kind: &str, device: Option<&std::path::Path>, json_out: bool) -> i32 {
    let devices = output::loopback_devices();
    let chosen = output::choose(kind, device);
    let gst_ok = gst::init().is_ok();
    let decoder = if gst_ok { pick_decoder() } else { "avdec_h264".to_owned() };
    let has = |name: &str| gst_ok && gst::ElementFactory::find(name).is_some();
    let has_decoder = has("vah264dec") || has("avdec_h264") || has(&decoder);
    let sink_ok = match &chosen {
        Ok(Output::V4l2 { .. }) => has("v4l2sink"),
        Ok(Output::PipeWire) => has("pipewiresink"),
        Ok(Output::Discard) => true,
        Err(_) => false,
    };
    let core_ok = has("webrtcbin") && has("nicesrc") && has("rtph264depay") && has("h264parse") && has_decoder && sink_ok;

    if json_out {
        let (out_kind, dev_path, dev_label, desc, err) = match &chosen {
            Ok(Output::V4l2 { device, label }) => ("v4l2", Some(device.display().to_string()), Some(label.clone()), Some(chosen.as_ref().unwrap().describe()), None),
            Ok(Output::PipeWire) => ("pipewire", None, None, Some(chosen.as_ref().unwrap().describe()), None),
            Ok(Output::Discard) => ("none", None, None, Some(chosen.as_ref().unwrap().describe()), None),
            Err(e) => (kind, None, None, None, Some(e.to_string().lines().next().unwrap_or("unavailable").to_owned())),
        };
        let devs_json: Vec<Value> = devices
            .iter()
            .map(|(d, l)| json!({ "device": d.display().to_string(), "label": l }))
            .collect();
        let mut elems = serde_json::Map::new();
        for e in ["webrtcbin", "nicesrc", "rtph264depay", "h264parse", "vah264dec", "avdec_h264", "v4l2sink", "pipewiresink"] {
            elems.insert(e.to_owned(), Value::Bool(has(e)));
        }
        println!(
            "{}",
            json!({
                "output": out_kind,
                "device": dev_path,
                "label": dev_label,
                "description": desc,
                "error": err,
                "loopbackDevices": devs_json,
                "v4l2loopbackLoaded": output::v4l2loopback_loaded(),
                "secureBootEnabled": output::secure_boot_enabled(),
                "elements": elems,
                "ready": core_ok,
                "runningPid": running_pid(),
            })
        );
        return if chosen.is_ok() && core_ok { 0 } else { 1 };
    }

    match &chosen {
        Ok(out) => println!("frames would go to: {}", out.describe()),
        Err(e) => {
            eprintln!("Error: {e}");
            return 1;
        }
    }
    if devices.is_empty() {
        println!("\n{}", output::SETUP_HINT);
    } else {
        for (dev, label) in devices {
            println!("  v4l2loopback device: {} \"{label}\"", dev.display());
        }
    }
    if gst_ok {
        for e in CHECK_ELEMENTS {
            println!("  {e:<14} {}", if has(e) { "ok" } else { "MISSING" });
        }
        println!("  {:<14} {}", "vah264dec", if has("vah264dec") { "ok (hardware)" } else { "missing (using software decode)" });
    }
    match running_pid() {
        Some(pid) => println!("a session is running (pid {pid})"),
        None => println!("no session running"),
    }
    0
}

fn stop_running() -> Result<i32> {
    let Some(pid) = running_pid() else {
        // Nothing local is running; still tell the phone, in case it kept streaming.
        let reply = send_once(proto::stop())?;
        println!("no webcam session running here; sent stop to the phone: {reply}");
        return Ok(0);
    };
    // SAFETY: kill(2) on the pid recorded by the running instance.
    unsafe { libc::kill(pid, libc::SIGTERM) };
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if running_pid().is_none() {
            println!("stopped (pid {pid})");
            return Ok(0);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    bail!("pid {pid} did not stop within 5 s")
}

/// Shared settings from `$XDG_CONFIG_HOME/smartconnect-linux/webcam.json`, read when CLI flags and
/// environment variables don't override them.
#[derive(Debug, Default, PartialEq, Eq)]
struct WebcamConfig {
    quality: Option<proto::Quality>,
    output: Option<String>,
    device: Option<PathBuf>,
}

fn parse_webcam_config(text: &str) -> WebcamConfig {
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return WebcamConfig::default();
    };
    let quality = v.get("quality").and_then(Value::as_str).and_then(proto::Quality::parse);
    let output = v
        .get("output")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| matches!(*s, "auto" | "v4l2" | "pipewire" | "none"))
        .map(str::to_owned);
    let device = v
        .get("device")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    WebcamConfig { quality, output, device }
}

fn load_webcam_config() -> WebcamConfig {
    let Some(base) = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    else {
        return WebcamConfig::default();
    };
    let Ok(text) = std::fs::read_to_string(base.join("smartconnect-linux").join("webcam.json")) else {
        return WebcamConfig::default();
    };
    parse_webcam_config(&text)
}

fn parse_size(s: &str) -> Result<(i32, i32)> {
    let (w, h) = s.split_once('x').context("--size needs WxH")?;
    Ok((w.parse()?, h.parse()?))
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cfg = load_webcam_config();
    let mut mode = "--start".to_owned();
    let mut kind = std::env::var("SMARTCONNECT_WEBCAM_OUTPUT")
        .ok()
        .filter(|s| !s.is_empty())
        .or(cfg.output)
        .unwrap_or_else(|| "auto".into());
    let mut device = std::env::var_os("SMARTCONNECT_WEBCAM_DEVICE")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or(cfg.device);
    let mut size = (1280, 720);
    let mut number: Option<i64> = None;
    let mut json_out = false;
    let mut quality = cfg.quality.unwrap_or(proto::Quality::High);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--output" => kind = it.next().context("--output needs a value")?.clone(),
            "--device" => device = Some(PathBuf::from(it.next().context("--device needs a path")?)),
            "--size" => size = parse_size(it.next().context("--size needs WxH")?)?,
            "--quality" => {
                let q = it.next().context("--quality needs low|medium|high|max")?;
                quality = proto::Quality::parse(q).with_context(|| format!("unknown quality {q:?}: use low|medium|high|max"))?;
            }
            "--json" => json_out = true,
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            m if m.starts_with("--") => mode = m.to_owned(),
            n => number = Some(n.parse().with_context(|| format!("unexpected argument {n:?}\n{USAGE}"))?),
        }
    }
    let code = match mode.as_str() {
        "--start" | "--answer" => {
            let out = output::choose(&kind, device.as_deref())?;
            run_session(mode == "--answer", out, size, quality)?
        }
        "--stop" => stop_running()?,
        "--check" => check(&kind, device.as_deref(), json_out),
        "--test-pattern" => test_pattern(output::choose(&kind, device.as_deref())?, size, number.unwrap_or(10).max(1) as u64)?,
        "--switch-camera" | "--torch" | "--cameras" | "--zoom" => {
            let msg = match mode.as_str() {
                "--switch-camera" => proto::camera_command(proto::CMD_SWITCH_CAMERA, None),
                "--torch" => proto::camera_command(proto::CMD_TOGGLE_TORCH, None),
                "--cameras" => proto::camera_command(proto::CMD_QUERY_CAMERAS, None),
                _ => proto::camera_command(proto::CMD_ZOOM, Some(json!({ "state": number.context("--zoom needs a level")? }))),
            };
            println!("{}", send_once(msg)?);
            0
        }
        other => bail!("unknown option {other}\n{USAGE}"),
    };
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_shared_webcam_config() {
        let cfg = parse_webcam_config(r#"{"quality":"max","output":"pipewire","device":"/dev/video10"}"#);
        assert_eq!(cfg.quality, Some(proto::Quality::Max));
        assert_eq!(cfg.output.as_deref(), Some("pipewire"));
        assert_eq!(cfg.device, Some(PathBuf::from("/dev/video10")));

        // Unknown values are ignored instead of failing.
        let bad = parse_webcam_config(r#"{"quality":"ultra","output":"bogus","device":""}"#);
        assert_eq!(bad, WebcamConfig::default());
        assert_eq!(parse_webcam_config("not json"), WebcamConfig::default());
    }
}
