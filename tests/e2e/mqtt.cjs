// Screenshare signaling over the built-in MQTT broker, with the same client library the web ui uses.
//   WS_URL=ws://host/mqtt TCP_URL=mqtt://host:8883 WEB_TOKEN=… USER_TOKEN=… USER_ID=… node mqtt.cjs
const mqtt = require(process.env.MQTT_MODULE || 'mqtt');
const { WS_URL, TCP_URL, WEB_TOKEN, USER_TOKEN, USER_ID: uid } = process.env;
let failed = false;
const check = (ok, what) => { console.log((ok ? 'ok   ' : 'FAIL ') + what); if (!ok) failed = true; };
const wait = ms => new Promise(r => setTimeout(r, ms));
function connect(url, opts) {
  return new Promise((res, rej) => {
    const c = mqtt.connect(url, Object.assign({ rejectUnauthorized: false, reconnectPeriod: 0, connectTimeout: 5000 }, opts));
    c.on('connect', () => res(c));
    c.on('error', rej);
  });
}
(async () => {
  let rejected = false;
  try { await connect(WS_URL, { clientId: 'x', username: 'nope' }); } catch (e) { rejected = true; }
  check(rejected, 'mqtt: a bad token is rejected');
  const browser = await connect(WS_URL, { clientId: 'web-1', username: WEB_TOKEN, protocolVersion: 5 });
  check(true, 'mqtt: browser connects over the websocket (protocol 5)');
  const got = [], tgot = [];
  browser.on('message', (t, m) => got.push([t, JSON.parse(m.toString())]));
  await browser.subscribeAsync(`user/${uid}/#`, { qos: 1 });
  let denied = false;
  try { denied = (await browser.subscribeAsync('user/somebody-else/#')).some(g => g.qos >= 128); } catch (e) { denied = true; }
  check(denied, 'mqtt: subscribing to another user is denied');
  const tablet = await connect(TCP_URL, { clientId: 'tab1', username: 'x', password: USER_TOKEN });
  check(true, 'mqtt: tablet connects over tcp (protocol 3.1.1)');
  tablet.on('message', (t, m) => tgot.push([t, JSON.parse(m.toString())]));
  await tablet.subscribeAsync(`user/${uid}/client/tab1/#`);
  const topic = id => `remarkable/screenshare/signaling/user/${uid}/client/${id}`;
  await tablet.publishAsync(topic('tab1'), JSON.stringify({ type: 'create-room', room: 'r' }), { qos: 1 });
  await wait(300);
  const created = got.find(g => g[1].type === 'room-created');
  check(!!created, 'mqtt: room-created reaches the browser');
  await browser.publishAsync(topic('web-1'), JSON.stringify({ type: 'join-active-room' }));
  await wait(300);
  const joined = got.find(g => g[1].type === 'room-joined');
  check(!!joined && joined[1].iceServers.ice_servers.length > 0, 'mqtt: room-joined carries the ice servers');
  await browser.publishAsync(topic('web-1'), JSON.stringify({ type: 'broadcast', roomId: created[1].roomId, payload: { type: 'request-offer' } }), { qos: 1 });
  await wait(300);
  const b = tgot.find(g => g[1].type === 'broadcast');
  check(!!b && b[1].clientId === 'web-1' && b[1].payload.type === 'request-offer', 'mqtt: broadcast is relayed to the tablet');
  await tablet.publishAsync(topic('tab1'), JSON.stringify({ type: 'direct', clientId: 'web-1', roomId: created[1].roomId, payload: { type: 'offer', sdp: 'x' } }), { qos: 1 });
  await wait(300);
  const d = got.find(g => g[1].type === 'direct');
  check(!!d && d[1].payload.sdp === 'x', 'mqtt: direct message is relayed to the browser');
  await browser.unsubscribeAsync(`user/${uid}/#`);
  await browser.endAsync();
  await tablet.endAsync();
  check(true, 'mqtt: unsubscribe and disconnect');
  process.exit(failed ? 1 : 0);
})().catch(e => { console.log('FAIL mqtt:', e.message); process.exit(1); });
