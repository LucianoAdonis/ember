// Where the neorgon workspace keeps the release toolkit and the App Store Connect
// key. Cinder lives in the ember repo, outside the workspace, so the path comes
// from NEORGON (default ~/Dev/Projects/neorgon). The key is yomu-ios's, read in
// place as every fleet app reads it: never copied, never printed.
import os from 'node:os';
import path from 'node:path';

export const NEORGON = path.resolve(process.env.NEORGON || path.join(os.homedir(), 'Dev/Projects/neorgon'));
export const TOOLKIT = path.join(NEORGON, 'tooling/ios-release');
export const KEYS = path.join(NEORGON, 'projects/yomu-ios');
export const BUNDLE_ID = 'com.neorgon.cinder';
