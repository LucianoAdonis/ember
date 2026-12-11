#!/usr/bin/env node
// Cinder's identifiers at Apple (team HD6UHW644B) through the App Store Connect
// API and the fleet's client. The API cannot make the App Store Connect app
// record: that is a web page (README, TestFlight).
//
//   node scripts/apple-ids.mjs plan      what exists
//   node scripts/apple-ids.mjs bundle    register com.neorgon.cinder and its memory capabilities
import path from 'node:path';
import { TOOLKIT, KEYS, BUNDLE_ID } from './asc.mjs';

const { client, relation } = await import(path.join(TOOLKIT, 'asc-client.mjs'));
const asc = client(KEYS);
const NAME = 'Cinder';
// The two entitlements in project.yml. Each needs its capability on the App ID,
// or the App Store profile leaves it out.
const CAPABILITIES = ['INCREASED_MEMORY_LIMIT', 'EXTENDED_VIRTUAL_ADDRESSING'];

async function bundle() {
  const found = await asc.all(`/v1/bundleIds?filter[identifier]=${BUNDLE_ID}&limit=200`);
  return found.find(b => b.attributes.identifier === BUNDLE_ID);
}
async function capabilities(id) {
  return (await asc.all(`/v1/bundleIds/${id}/bundleIdCapabilities`)).map(c => c.attributes.capabilityType);
}
async function appRecord() {
  return (await asc.all(`/v1/apps?filter[bundleId]=${BUNDLE_ID}`)).find(a => a.attributes.bundleId === BUNDLE_ID);
}

const [mode] = process.argv.slice(2);
if (mode === 'plan') {
  const found = await bundle();
  console.log(BUNDLE_ID, found ? `exists ${found.id}, capabilities: ${(await capabilities(found.id)).join(', ') || 'none'}` : 'missing');
  const app = await appRecord();
  console.log('App Store Connect app', app ? `${app.id}, "${app.attributes.name}", SKU ${app.attributes.sku}` : 'missing (made on the web page)');
} else if (mode === 'bundle') {
  let found = await bundle();
  if (found) {
    console.log('already registered', BUNDLE_ID, found.id);
  } else {
    found = (await asc.request('/v1/bundleIds', { method: 'POST', body: { data: {
      type: 'bundleIds', attributes: { identifier: BUNDLE_ID, name: NAME, platform: 'IOS' } } } })).data;
    console.log('registered', BUNDLE_ID, found.id);
  }
  const have = await capabilities(found.id);
  for (const capability of CAPABILITIES) {
    if (have.includes(capability)) { console.log(' ', capability, 'already on'); continue; }
    try {
      await asc.request('/v1/bundleIdCapabilities', { method: 'POST', body: { data: {
        type: 'bundleIdCapabilities', attributes: { capabilityType: capability },
        relationships: { bundleId: relation('bundleIds', found.id) } } } });
      console.log(' ', capability, 'enabled');
    } catch (error) {
      console.log(' ', capability, 'NOT enabled:', error.message);
      process.exitCode = 1;
    }
  }
} else {
  console.log('usage: node scripts/apple-ids.mjs plan | bundle');
  process.exitCode = 1;
}
