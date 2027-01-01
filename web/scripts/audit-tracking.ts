// Every control of the interface is either counted with a fixed key (data-kh-track) or left out on
// purpose (data-kh-notrack). A new button without one of them fails here. The list of keys is
// docs/tracking-registry.json: `bun run audit:tracking --write` updates it.
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { parseSync } from 'vite';
import { PATH_ROUTES } from '../src/lib/usage';

const APP = {
  surface: 'portal',
  /** The components themselves pass the key of their caller on. */
  skip: [/^src\/components\/ui\//],
  controls: new Set(('button a summary select A Button IconButton CopyButton Link CarbonLink Tabs Select Toggle Checkbox ContentSwitcher Modal ActionableNotification OverflowMenu CodeSnippet '
    + 'ToolButton TileGroup ProgressIndicator RadioButtonGroup DropdownMenu.Item DownloadButton Accordion').split(' ')),
  routes: { ...PATH_ROUTES, 'every other address': null } as Record<string, string | null>,
  events: {
    page_view: 'a screen is shown',
    control_activate: 'a control of the list below is used',
    plan_select: 'a plan is chosen in the order form (public plan code)',
    checkout_step: 'checkout opened, sign-in asked, order accepted',
    checkout_error: 'order refused, with a fixed word',
  },
};
const collect = (folder: string) => (readdirSync(folder, { recursive: true }) as string[]).map((path) => `${folder}/${path}`);
const read = (path: string) => readFileSync(path, 'utf8');
const violations: string[] = [];

const REGISTRY = '../docs/tracking-registry.json';
/** Same rule as the server: short words, nothing that looks like an identifier, a year or a domain. */
export const validKey = (key: string, max = 80) => key.length <= max && /^[a-z0-9]+([._-][a-z0-9]+)*$/.test(key)
  && !/\d{4}/.test(key) && !/\.(com|net|org)$/.test(key)
  && key.split(/[._-]/).every((part) => part.length <= 24 && !(part.length >= 8 && /^[0-9a-f]+$/.test(part) && /\d/.test(part)));

const controls = new Map<string, Set<string>>();
const excluded = new Map<string, number>();

type Node = { type?: string; start: number; end: number; [key: string]: any };
/** `visit` returns false to leave out everything inside. */
function walk(node: unknown, visit: (node: Node) => boolean | void) {
  if (!node || typeof node !== 'object') return;
  if (Array.isArray(node)) { for (const item of node) walk(item, visit); return; }
  if ((node as Node).type && visit(node as Node) === false) return;
  for (const [name, value] of Object.entries(node)) if (name !== 'parent') walk(value, visit);
}

/** Keys of an attribute: the texts it can be. A part that is computed from a fixed list is written "*". */
function keysOf(value: Node | null, source: string): string[] {
  if (!value) return [];
  if (value.type === 'Literal') return [String(value.value)];
  if (value.type === 'JSXExpressionContainer') return keysOf(value.expression, source);
  if (value.type === 'ConditionalExpression') return [...keysOf(value.consequent, source), ...keysOf(value.alternate, source)];
  if (value.type === 'TemplateLiteral') return [value.quasis.map((part: Node) => part.value.cooked).join('*')];
  if (value.type === 'CallExpression' && source.slice(value.callee.start, value.callee.end) === 'menuKey') {
    const area = value.arguments[1];
    return [`${area?.type === 'Literal' ? area.value : 'menu'}.*`];
  }
  return [];
}

for (const file of collect('src').filter((path) => path.endsWith('.tsx') && !APP.skip.some((pattern) => pattern.test(path))).sort()) {
  const source = read(file);
  const program = parseSync(file, source, { lang: 'tsx' }).program as unknown as Node;
  walk(program, (node) => {
    if (node.type !== 'JSXElement') return;
    const open = node.openingElement as Node;
    const tag = source.slice(open.name.start, open.name.end);
    const attributes = new Map<string, Node | null>(open.attributes.filter((item: Node) => item.type === 'JSXAttribute').map((item: Node) => [source.slice(item.name.start, item.name.end), item.value]));
    const line = source.slice(0, open.start).split('\n').length;
    const where = `${file}:${line} <${tag}>`;
    const kind = attributes.get('type')?.type === 'Literal' ? String(attributes.get('type')!.value) : '';
    const control = (APP.controls.has(tag) && !(tag === 'Switch' && attributes.has('fallback')))
      || (tag === 'input' && ['checkbox', 'radio', 'file'].includes(kind))
      || (/^(div|li|span|tr|ul|p|img)$/.test(tag) && attributes.has('onClick'));
    if (attributes.has('data-kh-notrack')) { excluded.set(file, (excluded.get(file) ?? 0) + 1); return false; }
    if (!attributes.has('data-kh-track')) {
      if (control) violations.push(`${where} has neither data-kh-track nor data-kh-notrack.`);
      return;
    }
    const keys = keysOf(attributes.get('data-kh-track') ?? null, source);
    if (!keys.length) violations.push(`${where}: the key must be a fixed text, menuKey() or a template on a fixed list.`);
    for (const key of keys) {
      if (!validKey(key.replaceAll('*', 'x'))) violations.push(`${where}: the key "${key}" is not valid.`);
      controls.set(key, (controls.get(key) ?? new Set()).add(file));
    }
  });
}

for (const [screen, route] of Object.entries(APP.routes)) if (route !== null && !validKey(route, 60)) violations.push(`The key "${route}" of the screen "${screen}" is not valid.`);

const registry = `${JSON.stringify({
  about: 'Generated by `bun run audit:tracking --write` in web/. Screens and controls counted in the usage statistics, only with the audience choice. "*" stands for an entry of a fixed list in the code. An excluded screen or control is never measured.',
  surface: APP.surface,
  routes: Object.fromEntries(Object.entries(APP.routes).filter(([, route]) => route !== null)),
  excludedScreens: Object.entries(APP.routes).filter(([, route]) => route === null).map(([screen]) => screen),
  events: APP.events,
  controls: Object.fromEntries([...controls].sort(([a], [b]) => (a < b ? -1 : 1)).map(([key, files]) => [key, [...files].map((file) => file.replace(/^src\//, '')).sort().join(', ')])),
  excludedControls: Object.fromEntries([...excluded].map(([file, count]) => [file.replace(/^src\//, ''), count])),
}, null, 1)}\n`;

if (process.argv.includes('--write')) writeFileSync(REGISTRY, registry);
else if (!existsSync(REGISTRY) || readFileSync(REGISTRY, 'utf8') !== registry) violations.push('docs/tracking-registry.json is not up to date: run `bun run audit:tracking --write`.');

if (violations.length) {
  console.error(`Usage tracking audit failed:\n${violations.join('\n')}`);
  process.exit(1);
}
console.log(`Usage tracking audit passed: ${controls.size} control keys, ${[...excluded.values()].reduce((sum, count) => sum + count, 0)} exclusions.`);
