'use strict';

const DIRECTIONS = [
  ['up', 'Up'], ['upRight', 'Up right'], ['right', 'Right'], ['downRight', 'Down right'],
  ['down', 'Down'], ['downLeft', 'Down left'], ['left', 'Left'], ['upLeft', 'Up left'],
];
const MAX_ITEMS = 8;
const TYPES = [
  ['folder', 'Folder', 'folder'], ['browser', 'Browser', 'globe'],
  ['program', 'Program', 'app'], ['terminal', 'Terminal', 'terminal'],
];
// The fields of each action, in the order they are written.
const FIELDS = {
  folder: ['path'],
  browser: ['browser', 'profile', 'url', 'exe'],
  program: ['path', 'args', 'workingDirectory', 'ifRunning'],
  terminal: ['path', 'command', 'shell'],
};
const ACCENTS = { segments: '#FFB224', glass: '#4C9BFF', cards: '#1F4FD8' };
const MOUSE = { enabled: true, button: 'XButton2', holdMs: 180, movePx: 12 };
const MODIFIERS = ['Ctrl', 'Alt', 'Shift', 'Win'];
const KEYS = [
  'Space', 'Tab', 'Enter', 'Backspace', 'Insert', 'Delete', 'Home', 'End', 'PageUp', 'PageDown',
  'Left', 'Up', 'Right', 'Down',
  ...'ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789',
  ...Array.from({ length: 24 }, (_, i) => `F${i + 1}`),
];

const $ = (id) => document.getElementById(id);
const page = { tab: 'menu', dir: 'up', item: null, problem: null, message: null, conflict: false };
let server; // What the app sent: icons, browsers, profiles, path, text.
let config; // Being edited.
let saved; // Text of the config without changes.
const missing = new Set(); // Addresses of pictures that did not load.
const remembered = new WeakMap(); // What a switch of type would lose, by entry.
const settled = new WeakMap(); // The program path to draw while another is being typed, by action.

/* Building elements */

function fill(element, props, children) {
  for (const [name, value] of Object.entries(props ?? {})) {
    if (value === undefined || value === null || value === false) continue;
    if (name.startsWith('on')) element.addEventListener(name.slice(2), value);
    else if (name === 'value') element.value = value;
    else element.setAttribute(name, value === true ? '' : value);
  }
  element.append(...children.flat().filter((child) => child !== null && child !== undefined && child !== false));
  return element;
}
const h = (tag, props, ...children) => {
  const element = document.createElement(tag);
  if (tag === 'button') element.type = 'button';
  // A select only accepts a value once its options are there.
  const { value, ...rest } = props ?? {};
  fill(element, rest, children);
  if (value !== undefined) element.value = value;
  return element;
};
const s = (tag, props, ...children) =>
  fill(document.createElementNS('http://www.w3.org/2000/svg', tag), props, children);

function builtIn(name) {
  const source = new DOMParser().parseFromString(server.icons[name], 'image/svg+xml');
  const svg = document.importNode(source.documentElement, true);
  svg.setAttribute('aria-hidden', 'true');
  return svg;
}

/* Icons: the same choices as the wheel makes */

function iconOf(icon, action) {
  const fallback = action ? TYPES.find(([type]) => type === action.type)[2] : 'grid';
  if (icon && Object.hasOwn(server.icons, icon)) return { name: icon };
  let query = null;
  if (icon) query = `icon=${encodeURIComponent(icon)}`;
  else if (action?.type === 'program' || action?.type === 'browser') {
    const program = settled.get(action) ?? (action.type === 'program' ? action.path : action.exe);
    if (program) query = `program=${encodeURIComponent(program)}`;
    else if (action.type === 'browser') query = `browser=${action.browser}`;
  }
  const url = query && `picture?${query}`;
  return !url || missing.has(url) ? { name: fallback, missing: Boolean(icon) } : { url, fallback };
}

/** Puts the fallback in place, and leaves the rest of the page alone: someone may be typing. */
function onMissing({ url, fallback }, icon, place) {
  return (event) => {
    event.target.replaceWith(fill(builtIn(fallback), place, []));
    if (missing.has(url)) return;
    missing.add(url);
    // Only a chosen icon has a warning to show.
    if (icon) afterClick(render);
  };
}

function glyph(icon, action) {
  const found = iconOf(icon, action);
  const inner = found.url
    ? h('img', { src: found.url, alt: '', onerror: onMissing(found, icon) })
    : builtIn(found.name);
  return h('span', { class: 'glyph' }, inner);
}

function wheelIcon(icon, action, x, y, size) {
  const found = iconOf(icon, action);
  const place = { x: x - size / 2, y: y - size / 2, width: size, height: size };
  if (found.url) return s('image', { ...place, href: found.url, onerror: onMissing(found, icon, place) });
  return fill(builtIn(found.name), place, []);
}

/* The wheel, with the sizes of the Segments theme */

const radians = (degrees) => (degrees * Math.PI) / 180;
const at = (radius, degrees) => [radius * Math.cos(radians(degrees)), radius * Math.sin(radians(degrees))];

function sector(inner, outer, middle, width, gap) {
  const corner = (radius, side) => {
    const inset = (gap / 2 / radius) * (180 / Math.PI);
    return at(radius, middle + side * (width / 2 - inset)).map((n) => n.toFixed(2)).join(' ');
  };
  return `M${corner(inner, -1)}L${corner(outer, -1)}A${outer} ${outer} 0 0 1 ${corner(outer, 1)}`
    + `L${corner(inner, 1)}A${inner} ${inner} 0 0 0 ${corner(inner, -1)}Z`;
}

const measure = document.createElement('canvas').getContext('2d');
function shorten(text, width) {
  measure.font = '600 14px "Segoe UI Variable Text", "Segoe UI", sans-serif';
  if (measure.measureText(text).width <= width) return text;
  let cut = [...text];
  while (cut.length && measure.measureText(`${cut.join('')}…`).width > width) cut.pop();
  return `${cut.join('').trimEnd()}…`;
}

function wedge(key, className, label, choose, ...children) {
  return s('g', {
    class: `wedge ${className}`, role: 'button', tabindex: 0, 'data-key': key, 'aria-label': label,
    'aria-pressed': className.includes(' on') ? 'true' : 'false',
    onclick: choose,
    onkeydown: (event) => {
      if (event.key !== 'Enter' && event.key !== ' ') return;
      event.preventDefault();
      choose();
    },
  }, ...children);
}

function drawWheel() {
  const drawing = s('svg', { viewBox: '-262 -262 524 524' }, s('circle', { class: 'hub', r: 64 }));
  DIRECTIONS.forEach(([dir, name], index) => {
    const angle = index * 45 - 90;
    const entry = config.menu[dir];
    const [x, y] = at(121, angle);
    const on = page.tab === 'menu' && page.dir === dir;
    const label = entry ? `${name}: ${entry.label}` : `${name}: empty`;
    drawing.append(wedge(`dir-${dir}`, `${entry ? '' : 'empty'}${on ? ' on' : ''}`, label, () => select(dir),
      s('path', { d: sector(72, 170, angle, 45, 4) }),
      entry?.items && s('path', { class: 'band', d: sector(165, 170, angle, 45, 4) }),
      entry
        ? [wheelIcon(entry.icon, entry.action, x, y - 11, 24),
          s('text', { x, y: y + 20 }, shorten(entry.label, 74))]
        : s('text', { x, y: y + 5 }, '+')));
    if (!on || !entry?.items) return;
    const count = entry.items.length + (entry.items.length < MAX_ITEMS ? 1 : 0);
    for (let i = 0; i < count; i += 1) {
      const item = entry.items[i];
      const middle = angle + (i - (count - 1) / 2) * 26;
      const [tx, ty] = at(214, middle);
      drawing.append(wedge(`item-${i}`, `sub${item ? '' : ' empty'}${item && page.item === i ? ' on' : ''}`,
        item ? item.label : 'Add an item', () => (item ? select(dir, i) : addItem()),
        s('path', { d: sector(176, 252, middle, 26, 4) }),
        s('text', { x: tx, y: ty + 5 }, item ? shorten(item.label, 68) : '+')));
    }
  });
  const target = current();
  if (page.tab === 'menu' && target) {
    drawing.append(s('text', { class: 'hub-text', y: 5 }, shorten(target.label, 108)));
  }
  $('wheel').replaceChildren(drawing);
  $('hint').textContent = page.tab === 'look' && config.theme !== 'segments'
    ? 'This is always the Segments wheel. Your theme shows when you open the real one.'
    : 'Pick a spot on the wheel to change it.';
}

/* Editing the menu */

const spot = () => config.menu[page.dir];
const current = () => (page.item === null ? spot() : spot()?.items?.[page.item]);
const directionName = (dir) => DIRECTIONS.find(([key]) => key === dir)[1];

function select(dir, item = null) {
  Object.assign(page, { tab: 'menu', dir, item, problem: null });
  render();
}

function newAction(type) {
  if (type !== 'browser') return { type, path: '' };
  const first = server.profiles[0];
  return { type, browser: first?.browser ?? 'edge', profile: first?.folder ?? 'Default' };
}

function addItem() {
  spot().items.push({ label: '', action: newAction('folder') });
  select(page.dir, spot().items.length - 1);
  focusField('label');
}

function focusField(name) {
  document.querySelector(`#pane [data-field="${name}"]`)?.focus();
}

/** Text changes keep the pane as it is, so that typing is not interrupted. */
function touched() {
  if (page.problem) {
    page.problem = null;
    document.querySelectorAll('#pane .problem').forEach((element) => element.remove());
    document.querySelectorAll('#pane [aria-invalid]').forEach((element) => element.removeAttribute('aria-invalid'));
  }
  page.message = null;
  drawWheel();
  drawFooter();
}

function field(label, control, name) {
  const problem = name && page.problem?.field === name ? page.problem.message : null;
  if (name) control.dataset.field = name;
  if (problem) control.setAttribute('aria-invalid', 'true');
  return h('label', { class: 'field' }, h('span', {}, label), control,
    problem && h('span', { class: 'bad problem' }, problem));
}

const text = (object, key, props = {}) => h('input', {
  type: 'text', spellcheck: 'false', autocomplete: 'off', ...props, value: object[key] ?? '',
  oninput: (event) => { object[key] = event.target.value; touched(); },
});

const choices = (value, options, choose) => h('select', {
  value, onchange: (event) => { choose(event.target.value); render(); },
}, options.map(([key, name]) => h('option', { value: key }, name)));

const segmented = (label, value, options, choose) => h('div', { class: 'segmented', role: 'group', 'aria-label': label },
  options.map(([key, name]) => h('button', {
    'aria-pressed': key === value ? 'true' : 'false', 'data-key': `${label}-${key}`,
    onclick: () => { if (key !== value) { choose(key); render(); } },
  }, name)));

/** A path to type or to choose in a Windows dialog. */
function pathField(label, object, key, kind, name, props) {
  const input = text(object, key, props);
  // The picture of a program follows its path, once typed.
  if (key !== 'workingDirectory') {
    input.addEventListener('focus', () => settled.set(object, object[key] ?? ''));
    input.addEventListener('blur', () => settled.delete(object));
    input.addEventListener('change', () => { settled.delete(object); afterClick(render); });
  }
  const control = field(label, input, name);
  const button = h('button', {
    'data-key': `browse-${key}`,
    onclick: async () => {
      button.disabled = true;
      const path = await browse(kind, object[key]);
      button.disabled = false;
      if (!path) return;
      object[key] = path;
      const target = current();
      if (key === 'path' && target && !target.label.trim()) {
        target.label = path.split('\\').filter(Boolean).pop().replace(/\.(exe|lnk)$/i, '');
      }
      touched();
      render();
    },
  }, 'Browse…');
  const row = h('div', { class: 'row' });
  input.replaceWith(row);
  row.append(h('span', { class: 'grow' }, input), button);
  // A label must not wrap the button: clicking its text would press neither clearly.
  const box = h('div', { class: 'field' }, ...control.childNodes);
  input.setAttribute('aria-label', label);
  return box;
}

function actionFields(action) {
  const more = (keys, ...children) => h('details', { open: keys.some((key) => action[key]?.length) },
    h('summary', {}, 'More options'), h('div', { class: 'stack' }, children));
  switch (action.type) {
    case 'folder':
      return [pathField('Folder', action, 'path', 'folder', 'action.path')];
    case 'browser': {
      const browsers = server.browsers.map((b) => [b.key, b.installed ? b.name : `${b.name} (not installed)`]);
      const profiles = server.profiles.filter((p) => p.browser === action.browser).map((p) => [p.folder, p.name]);
      action.profile ??= 'Default';
      if (!profiles.some(([folder]) => folder === action.profile)) {
        profiles.push([action.profile, `${action.profile} (not found)`]);
      }
      return [
        field('Browser', choices(action.browser, browsers, (browser) => {
          action.browser = browser;
          action.profile = server.profiles.find((p) => p.browser === browser)?.folder ?? 'Default';
        })),
        field('Profile', choices(action.profile, profiles, (profile) => { action.profile = profile; }), 'action.profile'),
        field('Web address to open (optional)', text(action, 'url', { placeholder: 'https://' })),
        more(['exe'], pathField('Use another browser program', action, 'exe', 'program')),
      ];
    }
    case 'program': {
      const args = h('textarea', {
        rows: 3, spellcheck: 'false', value: (action.args ?? []).join('\n'),
        oninput: (event) => { action.args = event.target.value.split('\n').filter((line) => line !== ''); touched(); },
      });
      return [
        pathField('Program', action, 'path', 'program', 'action.path'),
        more(['args', 'workingDirectory', 'ifRunning'],
          field('Arguments, one per line', args),
          pathField('Start in folder', action, 'workingDirectory', 'folder'),
          field('If it is already running', choices(action.ifRunning ?? '', [
            ['', 'Switch to it, unless there are arguments'], ['focus', 'Switch to it'], ['new', 'Open another one'],
          ], (value) => { action.ifRunning = value; }))),
      ];
    }
    default:
      return [
        pathField('Start in folder', action, 'path', 'folder', 'action.path'),
        field('Command to run (optional)', text(action, 'command')),
        field('Shell', choices(action.shell ?? '', [
          ['', 'Windows PowerShell'], ['pwsh', 'PowerShell 7 (pwsh)'],
          ...(action.shell === 'powershell' ? [['powershell', 'Windows PowerShell (set explicitly)']] : []),
        ], (value) => { action.shell = value; })),
      ];
  }
}

function changeType(entry, type) {
  const memory = remembered.get(entry) ?? {};
  remembered.set(entry, memory);
  memory[entry.action.type] = entry.action;
  entry.action = memory[type] ?? newAction(type);
}

/** Between one action and a submenu. Nothing is lost until the page is closed. */
function changeKind(entry, kind) {
  const memory = remembered.get(entry) ?? {};
  remembered.set(entry, memory);
  if (kind === 'group') {
    memory.single = entry.action;
    entry.items = memory.items
      ?? (entry.action.path || entry.action.type === 'browser' ? [{ label: entry.label, action: entry.action }] : []);
    delete entry.action;
  } else {
    memory.items = entry.items;
    entry.action = memory.single ?? entry.items[0]?.action ?? newAction('folder');
    delete entry.items;
  }
}

function labelRow(entry) {
  const found = iconOf(entry.icon, entry.action);
  return h('div', { class: 'stack' },
    h('div', { class: 'row' },
      h('button', {
        class: 'icon-button', 'data-key': 'icon', title: 'Change icon',
        'aria-label': `Change icon, now ${entry.icon || 'automatic'}`, onclick: () => openPicker(entry),
      }, glyph(entry.icon, entry.action)),
      h('div', { class: 'grow' }, field('Name', text(entry, 'label'), 'label'))),
    found.missing && h('p', { class: 'bad' }, `The icon “${entry.icon}” was not found, so a standard one is shown.`));
}

function menuPane() {
  const entry = spot();
  if (!entry) {
    const create = (made) => () => { config.menu[page.dir] = made; page.message = null; render(); focusField('label'); };
    return [
      h('h1', {}, directionName(page.dir)),
      h('p', { class: 'quiet' }, 'Nothing here yet. Choose what this spot opens.'),
      h('div', { class: 'starters' },
        TYPES.map(([type, name, icon]) => h('button', {
          onclick: create({ label: '', action: newAction(type) }),
        }, glyph(icon), name)),
        h('button', { onclick: create({ label: '', items: [] }) }, glyph('grid'), 'Submenu')),
    ];
  }
  if (page.item !== null) {
    const item = entry.items[page.item];
    return [
      h('div', { class: 'head' },
        h('h1', {}, `Item in ${entry.label || directionName(page.dir)}`),
        h('button', { onclick: () => select(page.dir) }, 'Back to the list')),
      labelRow(item),
      typeAndFields(item),
      h('div', { class: 'block' }, h('div', {}, h('button', { onclick: () => removeItem(page.item) }, 'Remove item'))),
    ];
  }
  return [
    h('h1', {}, directionName(page.dir)),
    labelRow(entry),
    segmented('Opens', entry.items ? 'group' : 'single', [['single', 'One action'], ['group', 'A submenu']],
      (kind) => changeKind(entry, kind)),
    entry.items ? itemList(entry) : typeAndFields(entry),
    h('div', { class: 'block' },
      field('Position on the wheel', choices(page.dir,
        DIRECTIONS.map(([dir, name]) => {
          const other = dir !== page.dir && config.menu[dir];
          return [dir, other ? `${name} (swap with ${other.label})` : name];
        }),
        (dir) => {
          const other = config.menu[dir];
          config.menu[dir] = entry;
          if (other) config.menu[page.dir] = other;
          else delete config.menu[page.dir];
          page.dir = dir;
          page.message = null;
        })),
      h('div', {}, h('button', {
        onclick: () => { delete config.menu[page.dir]; page.message = null; page.problem = null; render(); },
      }, 'Empty this spot'))),
  ];
}

const typeAndFields = (entry) => h('div', { class: 'stack' },
  segmented('Type', entry.action.type, TYPES, (type) => changeType(entry, type)),
  actionFields(entry.action));

function removeItem(index) {
  spot().items.splice(index, 1);
  select(page.dir);
}

function itemList(entry) {
  const { items } = entry;
  const move = (from, to) => () => { items.splice(to, 0, ...items.splice(from, 1)); render(); };
  const rows = items.map((item, i) => {
    const name = item.label || 'Unnamed item';
    return h('li', {},
      h('button', { class: 'open', 'data-key': `open-${i}`, onclick: () => select(page.dir, i) },
        glyph(item.icon, item.action), h('span', {}, name)),
      h('button', { class: 'plain', disabled: i === 0, 'aria-label': `Move ${name} up`, title: 'Move up', onclick: move(i, i - 1) }, '↑'),
      h('button', { class: 'plain', disabled: i === items.length - 1, 'aria-label': `Move ${name} down`, title: 'Move down', onclick: move(i, i + 1) }, '↓'),
      h('button', { class: 'plain', 'aria-label': `Remove ${name}`, onclick: () => removeItem(i) }, 'Remove'));
  });
  const full = items.length >= MAX_ITEMS;
  return h('div', { class: 'stack' },
    items.length ? h('ul', { class: 'items' }, rows) : h('p', { class: 'quiet' }, 'This submenu is empty.'),
    h('div', { class: 'row' },
      h('button', { disabled: full, onclick: addItem }, 'Add item'),
      full && h('span', { class: 'quiet' }, `A submenu holds ${MAX_ITEMS} items at most.`)));
}

/* Look */

function themeDrawing(theme) {
  const accent = config.accents[theme];
  const drawing = s('svg', { viewBox: '-60 -44 120 88', 'aria-hidden': 'true' });
  if (theme === 'segments') {
    drawing.append(s('circle', { r: 13, fill: '#15171a' }), ...DIRECTIONS.map((_, i) => s('path', {
      d: sector(16, 40, i * 45 - 90, 45, 2), fill: i === 1 ? accent : '#202327',
    })));
  } else if (theme === 'glass') {
    drawing.append(s('circle', { r: 41, fill: '#12151b', 'fill-opacity': 0.9 }), ...DIRECTIONS.map((_, i) => {
      const [cx, cy] = at(29, i * 45 - 90);
      return s('circle', { cx, cy, r: 8, fill: i === 1 ? accent : '#414957' });
    }));
  } else {
    const centers = [[0, -32], [40, -17], [41, 0], [40, 17], [0, 32], [-40, 17], [-41, 0], [-40, -17]];
    drawing.append(s('circle', { r: 6, fill: '#fff', stroke: '#aab3c0' }), ...centers.map(([x, y], i) => s('rect', {
      x: x - 17, y: y - 6, width: 34, height: 12, rx: 3, fill: i === 1 ? accent : '#fff', stroke: '#aab3c0',
    })));
  }
  return drawing;
}

function lookPane() {
  const themes = [['segments', 'Segments'], ['glass', 'Glass'], ['cards', 'Cards']];
  const { theme } = config;
  const change = () => { page.message = null; render(); };
  return [
    h('h1', {}, 'Look'),
    h('div', { class: 'themes', role: 'radiogroup', 'aria-label': 'Theme' }, themes.map(([key, name]) => h('label', { class: 'theme' },
      themeDrawing(key),
      h('span', { class: 'check' }, h('input', {
        type: 'radio', name: 'theme', 'data-key': `theme-${key}`, checked: key === theme,
        onchange: () => { config.theme = key; change(); },
      }), name)))),
    h('div', { class: 'row' },
      h('label', { class: 'check' },
        h('input', {
          type: 'color', 'data-key': 'accent', value: config.accents[theme],
          oninput: (event) => { config.accents[theme] = event.target.value.toUpperCase(); applyAccent(); touched(); },
          onchange: change,
        }),
        `Highlight color for ${themes.find(([key]) => key === theme)[1]}`),
      config.accents[theme].toUpperCase() !== ACCENTS[theme] && h('button', {
        class: 'plain', onclick: () => { config.accents[theme] = ACCENTS[theme]; change(); },
      }, 'Reset')),
  ];
}

function applyAccent() {
  const accent = config.accents[config.theme];
  const light = [1, 3, 5].map((i) => parseInt(accent.slice(i, i + 2), 16) / 255)
    .map((c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4))
    .reduce((sum, c, i) => sum + c * [0.2126, 0.7152, 0.0722][i], 0);
  // Whichever of the two has the better contrast, like the wheel.
  const dark = (light + 0.05) / 0.0585 >= 1.05 / (light + 0.05);
  document.documentElement.style.setProperty('--accent', accent);
  document.documentElement.style.setProperty('--on-accent', dark ? '#15171a' : '#ffffff');
}

/* General */

function readChord(keys) {
  const parts = keys.split('+').map((part) => part.trim().toLowerCase());
  return {
    held: MODIFIERS.filter((name) => parts.includes(name.toLowerCase())),
    key: KEYS.find((name) => parts.includes(name.toLowerCase())) ?? 'Space',
  };
}

function generalPane() {
  const { keyboard, mouse } = config.triggers;
  const chord = readChord(keyboard.keys);
  const write = () => {
    keyboard.keys = [...MODIFIERS.filter((name) => chord.held.includes(name)), chord.key].join('+');
    page.message = null;
    page.problem = null;
  };
  const toggle = (object, key, label) => h('label', { class: 'check' }, h('input', {
    type: 'checkbox', checked: object[key], 'data-key': `toggle-${label}`,
    onchange: (event) => { object[key] = event.target.checked; page.message = null; render(); },
  }), label);
  const number = (key, label, max) => field(label, h('input', {
    type: 'number', min: 1, max, value: mouse[key],
    oninput: (event) => { mouse[key] = Math.max(0, Math.round(Number(event.target.value))); touched(); },
  }), `mouse.${key}`);
  const problem = page.problem?.field === 'keyboard.keys' && page.problem.message;
  return [
    h('h1', {}, 'General'),
    h('div', { class: 'stack' },
      toggle(keyboard, 'enabled', 'Open the wheel with the keyboard'),
      keyboard.enabled && h('div', { class: 'row wrap' },
        h('div', { class: 'chips', role: 'group', 'aria-label': 'Keys to hold' }, MODIFIERS.map((name) => h('button', {
          'aria-pressed': chord.held.includes(name) ? 'true' : 'false', 'data-key': `held-${name}`,
          onclick: () => {
            chord.held = chord.held.includes(name) ? chord.held.filter((n) => n !== name) : [...chord.held, name];
            write();
            render();
          },
        }, name))),
        h('div', { class: 'grow' }, fill(choices(chord.key, KEYS.map((key) => [key, key]),
          (key) => { chord.key = key; write(); }), { 'aria-label': 'Main key', 'data-field': 'keyboard.keys' }, []))),
      problem && h('p', { class: 'bad problem' }, problem)),
    h('div', { class: 'block' },
      toggle(mouse, 'enabled', 'Open the wheel with a side button of the mouse'),
      mouse.enabled && [
        segmented('Side button', mouse.button, [['XButton1', 'Back'], ['XButton2', 'Forward']],
          (button) => { mouse.button = button; page.message = null; }),
        number('holdMs', 'Hold time before it opens, in milliseconds', 2000),
        number('movePx', 'Or as soon as the pointer moves this many pixels', 200),
      ]),
    h('div', { class: 'block' }, toggle(config, 'startWithWindows', 'Start with Windows')),
    h('div', { class: 'block' },
      h('p', { class: 'quiet path' }, `Everything here is stored in ${server.path}`),
      h('div', {}, h('button', { onclick: openFile }, 'Open config file'))),
  ];
}

/* Icon picker */

let pickerEntry;

function openPicker(entry) {
  pickerEntry = entry;
  $('picker-search').value = '';
  $('picker-note').textContent = '';
  drawPicker();
  $('picker').showModal();
}

function choose(icon) {
  pickerEntry.icon = icon;
  $('picker').close();
  page.message = null;
  render();
}

function drawPicker() {
  const wanted = $('picker-search').value.trim().toLowerCase();
  const tile = (name, icon, picture) => h('button', {
    'aria-pressed': (pickerEntry.icon || '') === icon ? 'true' : 'false', onclick: () => choose(icon),
  }, picture, name);
  const names = Object.keys(server.icons).filter((name) => name.includes(wanted));
  $('picker-grid').replaceChildren(
    ...(wanted ? [] : [tile('automatic', '', glyph('', pickerEntry.action))]),
    ...names.map((name) => tile(name, name, glyph(name))),
    ...(names.length ? [] : [h('p', { class: 'quiet' }, 'No icon has that name.')]),
  );
}

$('picker-search').addEventListener('input', drawPicker);
$('picker-close').addEventListener('click', () => $('picker').close());
$('picker-file').addEventListener('click', async () => {
  $('picker-note').textContent = 'Choose a file in the Windows dialog.';
  const path = await browse('picture', pickerEntry.icon, (reason) => { $('picker-note').textContent = reason; });
  if (path) choose(path);
  else if (path === null) $('picker-note').textContent = '';
});

/* Talking to the app */

async function call(name, body) {
  let answer;
  try {
    answer = await fetch(name, body && { method: 'POST', body: JSON.stringify(body) });
  } catch {
    throw new Error('RadialDeck is not running. Start it, then open Settings from its tray icon.');
  }
  const type = answer.headers.get('Content-Type') ?? '';
  return { status: answer.status, data: type.includes('json') ? await answer.json() : {} };
}

function tell(message, isError = true) {
  page.message = { message, isError };
  drawFooter();
}

/** The chosen path, null if cancelled, undefined if it failed. */
async function browse(kind, start, fail = tell) {
  try {
    const { status, data } = await call('browse', { kind, start: start ?? '' });
    if (status === 200) return data.path;
    fail(data.message ?? 'The file window could not be opened.');
  } catch (error) {
    fail(error.message);
  }
  return undefined;
}

async function openFile() {
  try {
    const { status, data } = await call('edit', {});
    if (status !== 200) tell(data.message);
  } catch (error) {
    tell(error.message);
  }
}

/* Reading and writing the config */

const plain = (value) => JSON.parse(value.replace(/^\ufeff/, ''));

function adopt(state) {
  server = state;
  const read = plain(state.text);
  const theme = read.theme ?? 'segments';
  config = {
    theme,
    startWithWindows: read.startWithWindows ?? false,
    triggers: {
      keyboard: {
        enabled: read.triggers?.keyboard?.enabled ?? true,
        keys: read.triggers?.keyboard?.keys ?? 'Ctrl+Alt+Space',
      },
      mouse: { ...MOUSE, ...read.triggers?.mouse },
    },
    accents: Object.fromEntries(Object.entries(ACCENTS).map(([key, color]) => [key, read.accents?.[key] ?? color])),
    menu: Object.fromEntries(Object.entries(read.menu ?? {}).filter(([, entry]) => entry)),
  };
  // Null means the same as absent.
  for (const entry of Object.values(config.menu)) {
    if (!entry.items) delete entry.items;
    if (!entry.action) delete entry.action;
  }
  saved = write();
  page.conflict = false;
  page.problem = null;
  if (page.item !== null && !current()) page.item = null;
}

const isSet = (value) => value !== undefined && value !== null && value !== '' && !(Array.isArray(value) && !value.length);

function cleaned() {
  const action = (from) => Object.fromEntries(
    ['type', ...FIELDS[from.type]].filter((key) => key === 'path' || key === 'profile' || isSet(from[key]))
      .map((key) => [key, from[key]]),
  );
  const item = (from) => ({
    label: from.label,
    ...(isSet(from.icon) && { icon: from.icon }),
    ...(from.items ? { items: from.items.map(item) } : { action: action(from.action) }),
  });
  return {
    version: 1,
    ...config,
    menu: Object.fromEntries(DIRECTIONS.filter(([dir]) => config.menu[dir]).map(([dir]) => [dir, item(config.menu[dir])])),
  };
}

/** Laid out like the first config: one line for each setting, item or action. */
function layOut(value, indent = '') {
  if (value === null || typeof value !== 'object') return JSON.stringify(value);
  const isList = Array.isArray(value);
  const [open, close] = isList ? '[]' : '{}';
  const inner = `${indent}  `;
  const parts = (space) => (isList
    ? value.map((child) => layOut(child, space))
    : Object.entries(value).map(([key, child]) => `${JSON.stringify(key)}: ${layOut(child, space)}`));
  if (!parts(inner).length) return open + close;
  const isSpread = value.menu || value.keyboard || value.items || (isList && typeof value[0] === 'object')
    || Object.values(value).some((child) => child?.label);
  if (!isSpread) return isList ? `[${parts(inner).join(', ')}]` : `{ ${parts(inner).join(', ')} }`;
  return `${open}\n${parts(inner).map((part) => inner + part).join(',\n')}\n${indent}${close}`;
}

const write = () => `${layOut(cleaned())}\n`;
const isDirty = () => write() !== saved;

/** Shows where the app found a problem. */
function showProblem({ path, message }) {
  const readable = message === 'must not be empty' ? 'This cannot be empty.' : `${message[0].toUpperCase()}${message.slice(1)}.`;
  const inMenu = /^menu\.(\w+)(?:\.items\[(\d+)\])?\.?(.*)$/.exec(path);
  if (inMenu) {
    Object.assign(page, { tab: 'menu', dir: inMenu[1], item: inMenu[2] === undefined ? null : Number(inMenu[2]) });
    page.problem = { field: inMenu[3], message: readable };
  } else if (path.startsWith('triggers.')) {
    page.tab = 'general';
    page.problem = { field: path.slice('triggers.'.length), message: readable };
  }
  page.message = { message: page.problem ? 'Not saved. One setting needs your attention.' : `Not saved. ${readable}`, isError: true };
  render();
  if (page.problem) focusField(page.problem.field);
}

let saving = false;
async function save() {
  if (saving || !isDirty()) return;
  saving = true;
  drawFooter();
  const content = write();
  try {
    const { status, data } = await call('save', { base: page.conflict ? null : server.text, text: content });
    if (status === 200) {
      server.text = content;
      saved = content;
      page.conflict = false;
      page.problem = null;
      page.message = { message: 'Changes saved. The wheel is already using them.' };
    } else if (status === 409) {
      page.conflict = true;
      page.message = { message: 'The settings were also changed somewhere else, such as the tray menu. Save again to keep yours, or discard them.', isError: true };
    } else if (status === 422) {
      showProblem(data);
    } else {
      page.message = { message: `Not saved. ${data.message ?? 'RadialDeck refused the request.'}`, isError: true };
    }
  } catch (error) {
    page.message = { message: `Not saved. ${error.message}`, isError: true };
  }
  saving = false;
  drawFooter();
}

async function load() {
  let state;
  try {
    const answer = await call('state');
    state = answer.data;
    if (answer.status !== 200) throw new Error(state.message ?? 'Open Settings again from the tray icon.');
  } catch (error) {
    if (server) tell(error.message);
    else block('Settings cannot be read', error.message);
    return;
  }
  if (state.error) {
    block('The config file has a mistake', `${state.error}. Fix it in the file, then come back to this page.`, true);
    return;
  }
  $('blocked').hidden = true;
  $('app').hidden = false;
  missing.clear();
  adopt(state);
  render();
}

function block(title, reason, canOpen) {
  $('app').hidden = true;
  $('blocked').hidden = false;
  $('blocked').replaceChildren(h('div', { class: 'stack' }, h('h1', {}, title), h('p', {}, reason),
    h('div', { class: 'row' }, canOpen && h('button', { class: 'primary', onclick: openFile }, 'Open config file'),
      h('button', { onclick: load }, 'Try again'))));
}

/* Drawing the page */

let isPressed = false;
window.addEventListener('pointerdown', () => { isPressed = true; }, true);
for (const end of ['pointerup', 'pointercancel']) {
  window.addEventListener(end, () => { isPressed = false; }, true);
}

/** Redrawing while the mouse is down would replace the button under it and lose the click. */
function afterClick(draw) {
  if (isPressed) window.addEventListener('pointerup', () => setTimeout(draw), { once: true });
  else draw();
}

function drawFooter() {
  const dirty = isDirty();
  const { message, isError } = page.message ?? { message: dirty ? 'You have unsaved changes.' : 'Everything is saved.' };
  $('status').textContent = saving ? 'Saving…' : message;
  $('status').className = isError && !saving ? 'bad' : 'quiet';
  $('save').disabled = saving || !dirty;
  $('discard').disabled = saving || !dirty;
}

function render() {
  const { key, field: name } = document.activeElement?.dataset ?? {};
  applyAccent();
  drawWheel();
  $('tabs').replaceChildren(...[['menu', 'Menu'], ['look', 'Look'], ['general', 'General']].map(([tab, label]) => h('button', {
    'aria-current': page.tab === tab ? 'page' : null, 'data-key': `tab-${tab}`,
    onclick: () => { page.tab = tab; page.problem = null; render(); },
  }, label)));
  const pane = { menu: menuPane, look: lookPane, general: generalPane }[page.tab]();
  $('pane').replaceChildren(...pane.flat().filter(Boolean));
  drawFooter();
  // Everything was redrawn: put the keyboard back where it was.
  const again = key ? `[data-key="${key}"]` : name && `[data-field="${name}"]`;
  if (again) document.querySelector(again)?.focus({ preventScroll: true });
}

$('save').addEventListener('click', save);
$('discard').addEventListener('click', () => { page.message = null; page.item = null; load(); });
document.addEventListener('keydown', (event) => {
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 's') {
    event.preventDefault();
    save();
  }
});
window.addEventListener('beforeunload', (event) => { if (config && isDirty()) event.preventDefault(); });
// Pick up what changed in the tray menu or in the file meanwhile.
window.addEventListener('focus', async () => {
  if ($('app').hidden) { if (!$('blocked').hidden) load(); return; }
  if (saving || isDirty() || $('picker').open) return;
  try {
    const { status, data } = await call('state');
    if (status === 200 && data.text !== server.text && !isDirty()) load();
  } catch { /* Told when saving. */ }
});
load();
