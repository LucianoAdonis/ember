#!/usr/bin/env node
// Cinder on TestFlight, through the fleet's release toolkit with yomu-ios's key
// (scripts/asc.mjs). Same shape as Pittari's scripts/testflight.mjs.
//
//   node scripts/testflight.mjs group               the internal group "Cinder Test" and the account holder in it
//   node scripts/testflight.mjs tool <file> [args]  a toolkit command (export.mjs, release.mjs) with the key
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { TOOLKIT, KEYS, BUNDLE_ID } from './asc.mjs';

const { client, credentials, relation } = await import(path.join(TOOLKIT, 'asc-client.mjs'));
const GROUP = 'Cinder Test';

const [mode, ...args] = process.argv.slice(2);
if (mode === 'tool') {
  const [file, ...rest] = args;
  if (!/^[a-z-]+\.mjs$/.test(file || '')) throw new Error('usage: tool <toolkit file> [args]');
  const auth = credentials(KEYS);
  const run = spawnSync(process.execPath, [path.join(TOOLKIT, file), ...rest], {
    stdio: 'inherit',
    env: { ...process.env, ASC_KEY_PATH: auth.keyPath, ASC_KEY_ID: auth.keyID, APPLE_ISSUER_ID: auth.issuer },
  });
  process.exitCode = run.status ?? 1;
} else if (mode === 'group') {
  const asc = client(KEYS);
  const app = (await asc.all(`/v1/apps?filter[bundleId]=${BUNDLE_ID}`)).find(a => a.attributes.bundleId === BUNDLE_ID);
  if (!app) throw new Error('no App Store Connect app for com.neorgon.cinder yet (README, TestFlight)');
  console.log(`app ${app.id}`);
  const groups = await asc.all(`/v1/apps/${app.id}/betaGroups?limit=200`);
  let group = groups.find(g => g.attributes.name === GROUP);
  if (group && !group.attributes.isInternalGroup) throw new Error(`${GROUP} exists but is not internal`);
  if (!group) {
    group = (await asc.request('/v1/betaGroups', { method: 'POST', body: { data: {
      type: 'betaGroups',
      attributes: { name: GROUP, isInternalGroup: true, hasAccessToAllBuilds: true },
      relationships: { app: relation('apps', app.id) },
    } } })).data;
    console.log(`${GROUP} made: ${group.id}`);
  } else {
    console.log(`${GROUP} exists: ${group.id}`);
  }
  // A tester record belongs to one app, so the account holder gets one here (Pittari's lesson).
  const holders = await asc.all('/v1/users?filter[roles]=ACCOUNT_HOLDER&limit=10');
  if (holders.length !== 1) throw new Error(`expected one account holder, found ${holders.length}`);
  const { username: email, firstName, lastName } = holders[0].attributes;
  const members = await asc.all(`/v1/betaGroups/${group.id}/betaTesters?limit=200`);
  if (members.some(m => m.attributes.email?.toLowerCase() === email.toLowerCase())) {
    console.log('  tester: the account holder, already in the group');
  } else {
    await asc.request('/v1/betaTesters', { method: 'POST', body: { data: {
      type: 'betaTesters', attributes: { email, firstName, lastName },
      relationships: { betaGroups: { data: [{ type: 'betaGroups', id: group.id }] } },
    } } });
    console.log('  tester: the account holder, added');
  }
} else {
  console.log('usage: node scripts/testflight.mjs group | tool <file> [args]');
  process.exitCode = 1;
}
