#!/usr/bin/env node
'use strict';
// Saving the page shown on the radio must refresh the packet-data view.
// Run with: node contrib/test-dashboard-packet-page.cjs
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

const source = fs.readFileSync(path.join(__dirname, '../crates/tetra-entities/src/net_dashboard/html.rs'), 'utf8');
const start = source.indexOf('let pdData=null,pdTimer=null;');
const end = source.indexOf('async function loadWap()', start);
assert.ok(start > 0 && end > start, 'packet-data refresh state is declared');
const script = source.slice(start, end);

function element(value) {
  return {
    textContent: '',
    value: value || '',
    checked: false,
    disabled: false,
    hidden: false,
    style: {},
    classList: {toggle() {}, add() {}, remove() {}},
    innerHTML: '',
  };
}

const ids = {};
function byId(id) {
  if (!ids[id]) ids[id] = element();
  return ids[id];
}
byId('page-packetdata').classList.contains = () => true;
byId('pd-page-save');
byId('pd-url');

const radios = {
  station: {value: 'station', checked: true, disabled: false},
  brew: {value: 'brew', checked: false, disabled: false},
  custom: {value: 'custom', checked: false, disabled: false},
};

const status = {
  cells: [{id: 0, enabled: true, address: '10.0.0.1', port: 9200}],
  timeslot: 4,
  radios: [],
  totals: {answers: 0, transfers_received: 0, transfers_confirmed: 0, transfers_failed: 0, segments_received: 0, segments_received_again: 0, segments_sent: 0, segments_sent_again: 0, fcs_errors: 0},
  last_transfer: null,
  last_web_page: null,
  page: {brew: false, custom: true, url: 'https://example.org/', open: false, brew_host: null},
};

const posts = [];
const timers = [];
const context = vm.createContext({
  document: {
    hidden: false,
    getElementById: id => byId(id),
    querySelector(selector) {
      if (selector === 'input[name="pd-source"]:checked') return Object.values(radios).find(radio => radio.checked) || null;
      const match = selector.match(/^input\[name="pd-source"\]\[value="(\w+)"\]$/);
      return match ? radios[match[1]] : null;
    },
  },
  fetch: async (url, options) => {
    if (url === '/api/wap-page') {
      posts.push(JSON.parse(options.body));
      status.page = {brew: false, custom: true, url: 'https://example.org/', open: false, brew_host: null};
      return {ok: true, status: 200, text: async () => '', json: async () => ({})};
    }
    if (url === '/api/packet-data') return {ok: true, status: 200, json: async () => status};
    throw new Error('unexpected ' + url);
  },
  setTimeout: (fn, ms) => { timers.push({fn, ms}); return timers.length; },
  clearTimeout: () => {},
  t: (key, vars) => vars ? key + JSON.stringify(vars) : key,
  escHtml: text => String(text),
  idCell: issi => String(issi),
  wgFmtBytes: n => String(n),
  applyTableStackLabels: () => {},
});

vm.runInContext(script, context);

(async () => {
  radios.station.checked = false;
  radios.custom.checked = true;
  byId('pd-url').value = 'https://example.org/';
  await context.pdSavePage();
  assert.equal(byId('pd-page-msg').textContent, 'pd_page_saved');
  assert.equal(byId('pd-msg').textContent, '');
  assert.deepEqual(posts, [{brew: false, custom: true, url: 'https://example.org/'}]);
  assert.equal(byId('pd-loaded').textContent, '—');
  assert.equal(radios.custom.checked, true);
  assert.equal(timers.length, 1);
  assert.equal(timers[0].ms, 3000);
  console.log('Packet-data page save refreshes the radio page choice.');
})().catch(error => {
  console.error(error);
  process.exit(1);
});
