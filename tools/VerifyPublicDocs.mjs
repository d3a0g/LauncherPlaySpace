import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const source = path.join(root, 'content/playspace-content');
const relative = (file) => path.relative(root, file).split(path.sep).join('/');
const read = (file) => fs.readFileSync(file, 'utf8');
const errors = [];
const markdown = [
  ...fs.readdirSync(root).filter((file) => file.endsWith('.md')),
  ...fs.readdirSync(path.join(root, 'docs'), { recursive: true })
    .filter((file) => file.endsWith('.md'))
    .map((file) => path.join('docs', file)),
];
let links = 0;
const checkedImages = new Set();
function check(file, target, isImage) {
  if (/^(?:[a-z][a-z0-9+.-]*:|\/\/|#)/i.test(target)) return;
  const filePart = decodeURI(target.split(/[?#]/)[0]);
  const resolved = path.resolve(path.dirname(file), filePart);
  links++;
  if (path.relative(root, resolved).startsWith('..') || !fs.existsSync(resolved)) {
    errors.push(`${relative(file)}: ${target}`);
    return;
  }
  const imagePath = /\.(?:png|webp|jpe?g|gif|svg)$/i.test(resolved);
  if ((isImage || imagePath) && !checkedImages.has(resolved)) {
    const bytes = fs.readFileSync(resolved);
    const png = bytes.subarray(0, 8).toString('hex') === '89504e470d0a1a0a';
    const webp = bytes.toString('ascii', 0, 4) === 'RIFF' && bytes.toString('ascii', 8, 12) === 'WEBP';
    const jpeg = bytes.subarray(0, 2).toString('hex') === 'ffd8';
    if (!png && !webp && !jpeg && !['.svg', '.gif'].includes(path.extname(resolved))) {
      errors.push(`${relative(file)}: invalid image ${target}`);
    }
    checkedImages.add(resolved);
  }
}
for (const name of markdown) {
  const file = path.join(root, name);
  const body = read(file).replace(/^(?:```|~~~)[^\n]*\n[\s\S]*?^(?:```|~~~)[^\n]*$/gm, '');
  for (const match of body.matchAll(/(!?)\[[^\]\n]+\]\(<?([^\s)>]+)>?(?:\s+"[^"]*")?\)/g)) {
    check(file, match[2], match[1] === '!');
  }
  for (const match of body.matchAll(/<img\b[^>]*\bsrc="([^"]+)"/gi)) check(file, match[1], true);
}
assert.deepEqual(errors, [], 'Broken documentation links or images');

const manifestSchema = JSON.parse(read(path.join(source, 'schemas/manifest.v1.schema.json')));
const envelopeSchema = JSON.parse(read(path.join(source, 'schemas/envelope.v1.schema.json')));
const draft = JSON.parse(read(path.join(source, 'themes/new-year/draft.json')));
const calendar = JSON.parse(read(path.join(source, 'calendar/example.json')));
assert.equal(draft.schemaVersion, manifestSchema.properties.schemaVersion.const);
assert.equal(draft.channel, manifestSchema.properties.channel.const);
assert(envelopeSchema.properties.keyId.enum.includes('primary-1'));
for (const field of manifestSchema.required) {
  if (field !== 'assets') assert(Object.hasOwn(draft, field), `Missing ${field} in the authoring draft`);
}
for (const rule of calendar) {
  assert.match(rule.start, /^\d{2}-\d{2}$/);
  assert.match(rule.end, /^\d{2}-\d{2}$/);
  assert(Number.isInteger(rule.priority) && rule.priority >= 0 && rule.priority <= 100);
}
console.log(`${markdown.length} Markdown files, ${links} local links, ${checkedImages.size} images and Live Design templates verified.`);
