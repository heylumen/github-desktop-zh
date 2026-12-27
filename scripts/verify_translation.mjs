// Usage: node scripts/verify_translation.mjs ORIGINAL TRANSLATED ACORN_MODULE [VERSION]
// Acorn 8.15.0 can be installed under .work with npm; see docs/3.6.10.md.
//
// Without VERSION, use the original default-deny display policy, except for
// the two exact, byte-for-byte historical 3.6.10 input/output pairs below.
// A string literal / template text may change ONLY when its ancestor chain
// ends in a reviewed display sink (UI property or reviewed display call).
// Variable declarations, assignments, returns, comparisons, object keys,
// enums, imports and all other contexts are protected.
// With VERSION, only the exact set of reviewed text sites on a pinned script
// may change. Both modes require identical AST structure and critical markers.
import fs from 'node:fs';
import assert from 'node:assert/strict';
import path from 'node:path';
import {createHash} from 'node:crypto';
import {pathToFileURL} from 'node:url';

const [originalPath, translatedPath, acornPath, release] = process.argv.slice(2);
if (!originalPath || !translatedPath || !acornPath || process.argv.length > 6) {
  throw new Error('Expected ORIGINAL TRANSLATED ACORN_MODULE [VERSION]');
}
const {parse, version} = await import(pathToFileURL(path.resolve(acornPath)).href);
assert.equal(version, '8.15.0', 'Use Acorn 8.15.0 for reproducible verification');
const file = path.basename(translatedPath);
const digest = data => createHash('sha256').update(data).digest('hex');
const source = fs.readFileSync(originalPath);
const output = fs.readFileSync(translatedPath);
const sites = [];

// These archived translations predate the display-context policy. A site list
// alone would let edits to those old non-display contexts bypass that policy.
// Require BOTH exact files, then check the same AST and reviewed offsets.
const ARCHIVE_3_6_10 = {
  'main.js': {
    original_sha256: '2f1afa93cfddec3d1e9e5634c40312a6842c6a6dc70c3757a4c53aa775f13857',
    translated_sha256: 'e1ecf9d0d5b2d848253874349d0ee7a8dadecf69fb9294c617e068341cca8e0d',
    sites_sha256: '8ede00afdd07720b474a2e1472b1ec0b3e580bed43a12712b2b34bc44dd48707',
  },
  'renderer.js': {
    original_sha256: '3a5b3789b9755ffcd61e2e9cd05f4964364cbbedf28ab9d5b343e425a7c23cd4',
    translated_sha256: '5ced5baccf49bd3d1f0f2e243799b49ff0cbd527da485b397396c0c1821c0494',
    sites_sha256: '1bed1a3df28414fe706e5a917efa1c40746f8cb9bea93c671537885e470997a2',
  },
};

function reviewedScript() {
  if (release === undefined) {
    const pair = ARCHIVE_3_6_10[file];
    if (pair && digest(source) === pair.original_sha256
        && digest(output) === pair.translated_sha256) return pair;
    return undefined;
  }
  const releases = JSON.parse(fs.readFileSync(new URL('./windows-releases.json', import.meta.url), 'utf8'));
  const script = releases[release]?.files?.[file];
  assert.ok(script, 'Unknown version or script');
  assert.equal(digest(source), script.original_sha256, 'Unexpected original script');
  return script;
}

const reviewed = reviewedScript();

// Do not silently substitute invalid bytes or strip a BOM before comparing offsets.
const utf8 = new TextDecoder('utf-8', {fatal: true, ignoreBOM: true});
const original = utf8.decode(source);
const translated = utf8.decode(output);
const before = parse(original, {ecmaVersion: 'latest'});
const after = parse(translated, {ecmaVersion: 'latest'});
let changedLiterals = 0;
let changedTemplateParts = 0;

// Only these UI properties may receive translated text.
const DISPLAY_PROPS = new Set([
  'label', 'title', 'placeholder', 'aria-label', 'ariaLabel', 'subtitle',
  'description', 'confirmationTitle', 'dialogTitle', 'tooltip', 'header',
  'heading', 'text', 'message', 'name', 'children', 'defaultMessage',
  'caption', 'alt', 'confirmButtonText', 'cancelButtonText',
]);

// Reviewed display / logging callees in the pinned bundle.
const DISPLAY_CALLS = new Set([
  'createElement', 'renderMenuBackedAction', 'renderFeatureModelPicker',
  'renderButtonGroupButton', 'p_',
]);

// Wrappers that do not change the meaning of an eventual display sink.
const TRANSPARENT = new Set([
  'ConditionalExpression', 'LogicalExpression', 'ParenthesizedExpression',
  'SequenceExpression', 'ArrayExpression', 'TemplateLiteral',
]);

function propertyName(node) {
  if (!node || node.type !== 'Property') return null;
  if (node.key.type === 'Identifier') return node.key.name;
  if (node.key.type === 'Literal') return String(node.key.value);
  return null;
}

function callName(node) {
  if (!node || node.type !== 'CallExpression') return null;
  if (node.callee.type === 'Identifier') return node.callee.name;
  if (node.callee.type === 'MemberExpression'
      && node.callee.property.type === 'Identifier') return node.callee.property.name;
  return null;
}

function isAllowedTextChange(ancestors) {
  if (!ancestors.length) return false;
  let elementIndex = null;
  for (let index = ancestors.length - 1; index >= 0; index -= 1) {
    const [parent, key] = ancestors[index];
    if (parent.type === 'Property' && key === 'value') {
      return DISPLAY_PROPS.has(propertyName(parent) || '');
    }
    if (parent.type === 'CallExpression' && key === 'arguments') {
      const name = callName(parent);
      if (!name) return false;
      if (name === 'createElement' && elementIndex === 0) return false;
      if (DISPLAY_CALLS.has(name)) return true;
      if (parent.callee.type === 'MemberExpression'
          && parent.callee.object.type === 'Identifier'
          && parent.callee.object.name === 'log'
          && ['error', 'warn', 'info'].includes(name)) return true;
      return false;
    }
    if (Array.isArray(parent) && typeof key === 'number') {
      elementIndex = key;
      continue;
    }
    if (TRANSPARENT.has(parent.type)) continue;
    return false;
  }
  return false;
}

function isProtected(node, parent, key) {
  if (!parent) return false;
  if (parent.type === 'Property' && key === 'key') return true;
  if (parent.type === 'Property' && ['className', 'id', 'kind', 'type', 'command',
      'accelerator', 'role', 'href', 'src'].includes(propertyName(parent))) return true;
  if (parent.type === 'MemberExpression' && key === 'property') return true;
  if (parent.type === 'SwitchCase' && key === 'test') return true;
  if (parent.type === 'BinaryExpression' && parent.operator !== '+') return true;
  if (parent.type === 'ImportExpression') return true;
  if (callName(parent) === 'createElement' && parent.arguments[0] === node) return true;
  // TypeScript enum reverse mapping: e[e.Notifications = 5] = "Notifications".
  if (parent.type === 'AssignmentExpression' && key === 'right'
      && parent.left.type === 'MemberExpression'
      && parent.left.property.type === 'AssignmentExpression') return true;
  return false;
}

function compare(a, b, parent, key, ancestors) {
  if (a === null || typeof a !== 'object') {
    assert.equal(b, a, `Non-text value changed: ${key}`);
    return;
  }
  assert.equal(typeof b, 'object');
  if (Array.isArray(a)) {
    assert.ok(Array.isArray(b));
    assert.equal(b.length, a.length, 'AST array length changed');
    a.forEach((value, index) => compare(
      value, b[index], parent, key, ancestors?.concat([[a, index]])));
    return;
  }
  if (a.type === 'Literal' && typeof a.value === 'string') {
    assert.equal(b.type, a.type);
    assert.equal(typeof b.value, 'string');
    if (b.value !== a.value) {
      if (reviewed) {
        assert.ok(!isProtected(a, parent, key), `Protocol/key/enum literal changed: ${a.value}`);
        sites.push([a, b]);
      } else {
        assert.ok(isAllowedTextChange(ancestors),
          `String literal changed outside reviewed display context: ${a.value}`);
        assert.match(b.value, /[\u3400-\u9fff]/u,
          `Replacement is not Chinese text: ${a.value}`);
      }
      changedLiterals++;
    }
  }
  if (a.type === 'TemplateElement' && a.value.raw !== b.value.raw) {
    if (reviewed) {
      sites.push([a, b]);
    } else {
      assert.ok(isAllowedTextChange(ancestors),
        `Template text changed outside reviewed display context: ${a.value.raw}`);
      assert.ok(/[\u3400-\u9fff]/u.test(b.value.raw)
        || /^[\s\p{P}\p{S}]*$/u.test(b.value.raw),
        `Template replacement is not Chinese text: ${b.value.raw}`);
    }
    changedTemplateParts++;
  }
  const keys = Object.keys(a).filter(k => !['start', 'end', 'raw'].includes(k));
  assert.deepEqual(Object.keys(b).filter(k => !['start', 'end', 'raw'].includes(k)), keys);
  for (const name of keys) {
    if (a.type === 'Literal' && typeof a.value === 'string' && name === 'value') continue;
    if (a.type === 'TemplateElement' && name === 'value') continue;
    compare(a[name], b[name], a, name, ancestors?.concat([[a, name]]));
  }
}

// The pinned mode uses original source offsets, so only the default mode needs ancestor chains.
compare(before, after, null, null, reviewed ? undefined : []);
if (reviewed) {
  // Acorn offsets are UTF-16 indices. Sorting includes interpolated literals inside templates.
  sites.sort(([a], [b]) => a.start - b.start || a.end - b.end);
  const locations = sites.map(([a]) => a.start + ':' + a.end).join(',');
  assert.equal(digest(locations), reviewed.sites_sha256, 'Changed an unreviewed site or missed a translation');
  // The pinned 3.6.10 renderer added one space before 29 translated literals.
  const archivedRenderer = release === undefined && file === 'renderer.js';
  let i = 0, j = 0;
  for (const [a, b] of sites) {
    const left = original.slice(i, a.start);
    const right = translated.slice(j, b.start);
    assert.ok(left === right || (archivedRenderer && left + ' ' === right),
      'Non-text bytes changed before position ' + a.start);
    i = a.end;
    j = b.end;
  }
  assert.ok(original.slice(i) === translated.slice(j), 'Non-text bytes changed after the final translation');
}
for (const marker of [release ?? '3.6.10', 'ucrt64', 'credential-desktop',
  'startBackgroundFetching', 'stopBackgroundFetching']) {
  assert.equal(translated.split(marker).length, original.split(marker).length,
    `Critical marker changed: ${marker}`);
}
assert.ok(changedLiterals + changedTemplateParts > 0, 'No translations applied');
// Preserve the validation schema of the archived provenance.json files.
const report = {
  file, changedLiterals, changedTemplateParts,
  structureUnchanged: true, protectedConstantsUnchanged: true,
};
if (!reviewed) report.displayContextEnforced = true;
if (release !== undefined) report.reviewedSitesSha256 = reviewed.sites_sha256;
console.log(JSON.stringify(report));
