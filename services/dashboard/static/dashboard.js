"use strict";

const byId = (id) => document.getElementById(id);
const number = new Intl.NumberFormat(undefined, { maximumFractionDigits: 0 });
const oneDecimal = new Intl.NumberFormat(undefined, { minimumFractionDigits: 1, maximumFractionDigits: 1 });
const clock = new Intl.DateTimeFormat(undefined, { hour: "2-digit", minute: "2-digit", second: "2-digit" });
const captureDate = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit", second: "2-digit" });
const historyLimit = 300;
const windowMs = 300_000;
let history = [];
let current = { link: "starting", health: {}, notifications: null, photos: [], detection: null };
let browser = "connecting";

function text(element, value) {
  if (element.textContent !== value) element.textContent = value;
}

function reading(id, value, format) {
  const element = byId(id);
  const available = Number.isFinite(value);
  text(element, available ? format(value) : "Unavailable");
  element.toggleAttribute("data-unavailable", !available);
}

function renderReadings() {
  const latest = history.at(-1);
  const host = latest?.host ?? {};
  reading("cpu", host.cpu_percent, (value) => `${oneDecimal.format(value)}%`);
  reading("memory", host.memory_used_mib, (value) => `${number.format(value)} MiB`);
  reading("temperature", host.temperature_c, (value) => `${oneDecimal.format(value)} °C`);
  const capacity = Number.isFinite(host.memory_total_mib)
    ? `of ${number.format(host.memory_total_mib)} MiB` : "Capacity unavailable";
  text(byId("memory-detail"), Number.isFinite(host.memory_percent)
    ? `${capacity} · ${oneDecimal.format(host.memory_percent)}% used` : capacity);
  for (const id of ["confirmed", "activity-confirmed"]) {
    reading(id, current.detection?.confirmed_events, number.format);
  }
  reading("positive", current.detection?.positive_frames, number.format);
  let updated = "Waiting for the first sample";
  if (latest) {
    const time = clock.format(latest.timestamp_ms);
    updated = browser === "connected" ? `Updated ${time}` : `Last update ${time}`;
  }
  text(byId("updated"), updated);
}

function badge(id, label, tone) {
  const element = byId(id);
  text(element, label);
  if (element.dataset.tone !== tone) element.dataset.tone = tone;
}

const serviceStates = {
  healthy: ["Healthy", "good"],
  starting: ["Starting", "waiting"],
  unhealthy: ["Unhealthy", "bad"],
  disconnected: ["Disconnected", "bad"],
  unavailable: ["Unavailable", "waiting"],
};

function service(name, health) {
  let label = serviceStates[health?.state] ?? ["Starting", "waiting"];
  let detail = health?.detail ?? "Waiting for a health check";
  if (browser !== "connected" && health) {
    label = ["Stale", "waiting"];
    detail = "Waiting for updated health";
  }
  badge(`${name}-status`, ...label);
  text(byId(`${name}-detail`), detail);
}

const outcomes = {
  disabled: "Disabled", pending: "Pending", mocked: "Mocked", photo_sent: "Photo sent",
  text_sent: "Text sent", played: "Played", failed: "Failed", timed_out: "Timed out",
  cooldown: "Cooldown", expired: "Expired", queue_full: "Queue full", interrupted: "Interrupted",
};
const workerFaults = ["failed", "timed_out", "queue_full"];

function worker(name, status) {
  if (current.link !== "live" || browser !== "connected" || !status) {
    badge(`${name}-status`, status ? "Stale" : "Unknown", "waiting");
    text(byId(`${name}-detail`), "Waiting for worker status");
    return;
  }
  const display = {
    disabled: ["Disabled", "neutral"],
    mock: ["Mock", "neutral"],
    enabled: ["Enabled", "good"],
  }[status.mode] ?? ["Unknown", "waiting"];
  const fault = workerFaults.includes(status.last_outcome);
  badge(`${name}-status`, ...(fault ? ["Attention", "bad"] : display));
  const last = outcomes[status.last_outcome];
  text(byId(`${name}-detail`), last ? `Last outcome · ${last}`
    : status.mode === "disabled" ? "Automatic alerts off" : "No notification attempts");
}

function renderStatus() {
  service("camera", current.health.camera);
  service("inference", current.health.inference);
  if (current.link === "live") {
    service("manager", current.event_manager);
  } else {
    const link = {
      starting: ["Starting", "waiting", "Waiting for the event feed"],
      stale: ["Stale", "waiting", "Event feed stopped sending updates"],
      disconnected: ["Disconnected", "bad", "Reconnecting to the event feed"],
    }[current.link];
    badge("manager-status", link[0], link[1]);
    text(byId("manager-detail"), link[2]);
  }
  worker("telegram", current.notifications?.telegram);
  worker("speaker", current.notifications?.speaker);
  const connection = {
    connected: ["Connected", "good", "Receiving live updates"],
    connecting: ["Connecting", "waiting", "Connecting to the dashboard"],
    stale: ["Stale", "waiting", "No recent dashboard updates"],
    disconnected: ["Disconnected", "bad", "Reconnecting automatically"],
  }[browser];
  badge("browser-status", connection[0], connection[1]);
  text(byId("browser-detail"), connection[2]);

  const services = [current.health.camera?.state, current.health.inference?.state, current.event_manager?.state];
  const workerFault = ["telegram", "speaker"].some((key) => workerFaults.includes(current.notifications?.[key]?.last_outcome));
  if (browser !== "connected") {
    badge("overall", connection[0], connection[1]);
  } else if (current.link === "live" && services.every((status) => status === "healthy") && !workerFault) {
    badge("overall", "Operational", "good");
  } else if (["live", "starting"].includes(current.link) && services.every((status) => !status || status === "starting" || status === "healthy") && !workerFault) {
    badge("overall", "Starting", "waiting");
  } else {
    badge("overall", "Degraded", "waiting");
  }
  renderGalleryState();
}

const photos = new Map();
const gallery = byId("gallery");

function make(tag, className) {
  const element = document.createElement(tag);
  if (className) element.className = className;
  return element;
}

function requestPhoto(card) {
  card.failed = false;
  card.image.hidden = false;
  card.retry.hidden = true;
  card.image.removeAttribute("src");
  card.image.src = `/api/photos/${encodeURIComponent(card.item.id)}`;
}

function makePhoto(item) {
  const node = make("li");
  node.dataset.eventId = item.id;
  const media = make("div", "photo-media");
  const image = make("img");
  image.loading = "lazy";
  image.decoding = "async";
  image.alt = `Wolf detection from ${item.camera_id}`;
  const retry = make("button");
  retry.type = "button";
  retry.hidden = true;
  retry.textContent = "Retry photo";
  retry.setAttribute("aria-label", `Photo unavailable. Retry photo for event ${item.id}`);
  const meta = make("div", "photo-meta");
  const date = make("time");
  const captured = new Date(item.captured_at_unix_ms);
  date.dateTime = captured.toISOString();
  date.title = captured.toISOString();
  date.textContent = captureDate.format(captured);
  const confidence = make("p", "confidence");
  confidence.textContent = `${oneDecimal.format(item.detection.confidence * 100)}% confidence`;
  const id = make("p", "event-id");
  id.textContent = item.id;
  id.setAttribute("aria-label", `Event ${item.id}`);
  const telegram = make("p", "delivery");
  const speaker = make("p", "delivery");
  const telegramValue = make("strong");
  const speakerValue = make("strong");
  telegram.append("Telegram · ", telegramValue);
  speaker.append("Speaker · ", speakerValue);
  media.append(image, retry);
  meta.append(date, confidence, id, telegram, speaker);
  node.append(media, meta);

  const card = { node, image, retry, failed: false, item, telegramValue, speakerValue };
  image.addEventListener("error", () => {
    card.failed = true;
    image.hidden = true;
    retry.hidden = false;
  });
  retry.addEventListener("click", () => requestPhoto(card));
  requestPhoto(card);
  return card;
}

function updatePhotoStatus(card, telegram, speaker) {
  card.item = { ...card.item, telegram, speaker };
  text(card.telegramValue, outcomes[telegram] ?? "Unknown");
  text(card.speakerValue, outcomes[speaker] ?? "Unknown");
}

function updateGallery(items) {
  current.photos = items.slice(0, 5);
  const ids = new Set(current.photos.map((item) => item.id));
  for (const [id, card] of photos) {
    if (!ids.has(id)) {
      card.node.remove();
      photos.delete(id);
    }
  }
  current.photos.forEach((item, index) => {
    let card = photos.get(item.id);
    if (!card) {
      card = makePhoto(item);
      photos.set(item.id, card);
    }
    updatePhotoStatus(card, item.telegram, item.speaker);
    const atIndex = gallery.children[index];
    if (card.node !== atIndex) gallery.insertBefore(card.node, atIndex ?? null);
  });
  renderGalleryState();
}

function renderGalleryState() {
  const count = photos.size;
  gallery.hidden = count === 0;
  byId("gallery-empty").hidden = count > 0;
  const live = current.link === "live" && browser === "connected";
  text(byId("gallery-state"), live ? "Latest confirmed wolf photographs" : count ? "Last received gallery" : "Event feed unavailable");
  text(byId("empty-title"), live ? "No confirmed wolf detections" : "Gallery unavailable");
  text(byId("empty-detail"), live ? "Photographs appear here after an event is confirmed."
    : "The gallery will update when the event feed connects.");
}

function retryMissingPhotos() {
  for (const card of photos.values()) if (card.failed) requestPhoto(card);
}

const palette = {
  grid: "#e3eae6", axis: "#53645b", cpu: "#146a55", memory: "#345b88", temperature: "#82540f",
};
const charts = [
  { id: "cpu-chart", series: [["cpu_percent", palette.cpu]], domain: () => [0, 100], empty: "CPU readings unavailable" },
  { id: "memory-chart", series: [["memory_used_mib", palette.memory]],
    domain: (values) => [0, Math.max(256, Math.ceil(Math.max(...values) / 256) * 256)], empty: "Memory readings unavailable" },
  { id: "temperature-chart", series: [["temperature_c", palette.temperature]],
    domain: (values) => [Math.floor(Math.min(...values) / 5) * 5 - 5, Math.ceil(Math.max(...values) / 5) * 5 + 5],
    empty: "Temperature readings unavailable" },
  { id: "activity-chart", series: [["confirmed_events", palette.cpu], ["positive_frames", palette.memory, [5, 3]]],
    domain: (values) => [0, Math.max(3, Math.ceil(Math.max(...values) / 3) * 3)], empty: "Detection statistics unavailable" },
];

function draw(chart) {
  const canvas = byId(chart.id);
  const blank = document.querySelector(`[data-empty="${chart.id}"]`);
  const width = canvas.clientWidth;
  const height = canvas.clientHeight;
  if (width < 60 || height < 30) return;
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  if (canvas.width !== Math.round(width * dpr) || canvas.height !== Math.round(height * dpr)) {
    canvas.width = Math.round(width * dpr);
    canvas.height = Math.round(height * dpr);
  }
  const ctx = canvas.getContext("2d");
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, width, height);
  ctx.font = "11px system-ui, sans-serif";
  ctx.fillStyle = palette.axis;
  const values = history.flatMap((entry) => chart.series.map(([key]) => (entry.detection?.[key] ?? entry.host[key])))
    .filter(Number.isFinite);
  blank.hidden = values.length > 0;
  if (!blank.hidden) text(blank, history.length ? chart.empty : "Waiting for samples");
  const [min, max] = values.length ? chart.domain(values) : [0, 1];
  const left = 39;
  const right = width - 8;
  const top = 9;
  const bottom = height - 23;
  const x = (fraction) => left + fraction * (right - left);
  const y = (value) => bottom - (value - min) / (max - min) * (bottom - top);
  ctx.textAlign = "right";
  ctx.textBaseline = "middle";
  ctx.strokeStyle = palette.grid;
  ctx.lineWidth = 1;
  for (let row = 0; row <= 3; row += 1) {
    const value = min + row * (max - min) / 3;
    const position = y(value);
    ctx.beginPath();
    ctx.moveTo(left, position);
    ctx.lineTo(right, position);
    ctx.stroke();
    if (values.length) ctx.fillText(number.format(value), left - 6, position);
  }
  ctx.textBaseline = "alphabetic";
  for (const minute of [5, 3, 1, 0]) {
    ctx.textAlign = minute === 5 ? "left" : minute === 0 ? "right" : "center";
    ctx.fillText(minute ? `−${minute}m` : "Now", x(1 - minute / 5), height - 5);
  }
  const latest = history.at(-1)?.timestamp_ms;
  if (!values.length || !Number.isFinite(latest)) return;
  for (const [key, color, dash = []] of chart.series) {
    ctx.strokeStyle = color;
    ctx.fillStyle = color;
    ctx.lineWidth = 1.7;
    ctx.lineJoin = "round";
    ctx.setLineDash(dash);
    ctx.beginPath();
    let previous = null;
    let last = null;
    for (const entry of history) {
      const value = entry.detection?.[key] ?? entry.host[key];
      if (!Number.isFinite(value)) {
        previous = null;
        continue;
      }
      const point = [x(1 - (latest - entry.timestamp_ms) / windowMs), y(value)];
      if (previous !== null && entry.timestamp_ms - previous <= 2200) ctx.lineTo(...point);
      else ctx.moveTo(...point);
      previous = entry.timestamp_ms;
      last = point;
    }
    ctx.stroke();
    ctx.setLineDash([]);
    if (last) {
      ctx.beginPath();
      ctx.arc(...last, 2.4, 0, 2 * Math.PI);
      ctx.fill();
    }
  }
}

function redraw() {
  for (const chart of charts) draw(chart);
}

const resized = new ResizeObserver(redraw);
for (const chart of charts) resized.observe(byId(chart.id).parentElement);

function receive(packet) {
  switch (packet.type) {
    case "snapshot":
      current = packet;
      history = packet.history.slice(-historyLimit);
      text(byId("metrics-source"), packet.metrics_source === "mock" ? "Mock host metrics" : "Raspberry Pi host");
      text(byId("event-metric-label"), `Confirmed ${packet.alert_class.toLowerCase()} events`);
      text(byId("frame-label"), `${packet.alert_class}-positive frames`);
      if (current.link === "live" || packet.photos.length > 0) updateGallery(packet.photos);
      if (current.link === "live") retryMissingPhotos();
      renderStatus();
      renderReadings();
      redraw();
      break;
    case "sample": {
      const sample = packet.sample;
      if (!history.length || sample.timestamp_ms > history.at(-1).timestamp_ms) history.push(sample);
      while (history.length > historyLimit || sample.timestamp_ms - history[0].timestamp_ms >= windowMs) history.shift();
      current.detection = current.link === "live" ? sample.detection : null;
      renderReadings();
      redraw();
      break;
    }
    case "health":
      current.health = packet.health;
      renderStatus();
      break;
    case "link":
      current.link = packet.link;
      current.detection = null;
      renderStatus();
      renderReadings();
      break;
    case "feed_health": {
      const recovered = current.link !== "live" && packet.link === "live";
      current.link = packet.link;
      current.event_manager = packet.event_manager;
      current.notifications = packet.notifications;
      if (recovered) retryMissingPhotos();
      renderStatus();
      break;
    }
    case "gallery":
      updateGallery(packet.photos);
      break;
    case "photo_status": {
      const card = photos.get(packet.id);
      if (card) updatePhotoStatus(card, packet.telegram, packet.speaker);
      break;
    }
  }
}

let socket;
let backoff = 1000;
let lastPacket = performance.now();
let reconnect;

function connect() {
  const url = new URL("/ws", window.location.href);
  url.protocol = window.location.protocol === "https:" ? "wss:" : "ws:";
  const connection = new WebSocket(url);
  socket = connection;
  lastPacket = performance.now();
  connection.addEventListener("message", ({ data }) => {
    if (socket !== connection) return;
    const packet = JSON.parse(data);
    lastPacket = performance.now();
    backoff = 1000;
    browser = "connected";
    receive(packet);
  });
  connection.addEventListener("close", () => {
    if (socket !== connection) return;
    socket = null;
    if (browser !== "stale") browser = "disconnected";
    current.detection = null;
    renderStatus();
    renderReadings();
    reconnect = setTimeout(connect, backoff);
    backoff = Math.min(backoff * 2, 8000);
  });
}

setInterval(() => {
  if (socket && performance.now() - lastPacket > 6000) {
    browser = "stale";
    renderStatus();
    socket.close();
  }
}, 1000);

window.addEventListener("pagehide", () => {
  clearTimeout(reconnect);
  const connection = socket;
  socket = null;
  connection?.close();
});
window.addEventListener("pageshow", ({ persisted }) => { if (persisted && !socket) connect(); });
connect();
