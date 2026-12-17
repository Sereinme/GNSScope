#!/usr/bin/env python3
"""Render the inclusive call tree in a macOS sample report, including waits."""

import argparse
from dataclasses import dataclass, field
from html import escape
from pathlib import Path
import re


@dataclass
class Node:
    name: str
    count: int
    children: list = field(default_factory=list)


def symbol(raw):
    name = raw.partition('  (in ')[0].partition('  [0x')[0].strip()
    if not name.startswith(('_R', '__R', '_ZN')):
        return name
    # Extract length-prefixed Rust identifiers. Skip crate disambiguators and
    # backreferences. This is a short display label, not a full v0 demangler.
    parts = []
    tokens = re.compile(r'Cs[0-9A-Za-z]+_|[sB][0-9A-Za-z]*_|\d+')
    end = 0
    while match := tokens.search(name, end):
        end = match.end()
        if not match[0].isdigit():
            continue
        start = match.end() + int(name[match.end():].startswith('_'))
        item = name[start:start + int(match[0])]
        if len(item) == int(match[0]) and item.isidentifier() and not re.fullmatch('h[0-9a-f]{16}', item):
            end = start + len(item)
            if not parts or item != parts[-1]:
                parts.append(item)
    if 'deserialize_struct' in parts or 'deserialize_seq' in parts:
        return 'serde_json::' + next(p for p in parts if p.startswith('deserialize_'))
    if 'visit_seq' in parts:
        return 'serde::visit_seq'
    if len(parts) > 5:
        parts = [parts[0], '…', *parts[-3:]]
    return '::'.join(parts) or 'Rust closure'


def parse(text):
    graph = text.split('Call graph:', 1)[1].split('Total number in stack', 1)[0]
    roots, stack = [], []
    for line in graph.splitlines():
        if not line.strip():
            continue
        match = re.fullmatch(r'([ +!:|]*)(\d+) (.*)', line)
        if not match:
            raise ValueError('unexpected sample row')
        prefix, count, raw = match.groups()
        depth = (len(prefix) - 4) // 2
        if depth == 0 and raw.startswith('Thread_'):
            name = raw.split('   ')[0]
            # A sampled main thread may have only its dispatch queue label.
            if re.search(r'\bcom\.apple\.main-thread\b', raw) and ':' not in name:
                name += ': main'
            stack = [Node(name, int(count))]
            roots.append(stack[0])
        elif 0 < depth <= len(stack):
            stack = stack[:depth]
            child = Node(symbol(raw), int(count))
            stack[-1].children.append(child)
            stack.append(child)
        else:
            raise ValueError('invalid call depth')
    selected = [r for r in roots if re.search(r': (main|gnsscope-replay|rune-task)\b', r.name)
                or any(re.search(r'Archive::load|replay::|open_replay', n.name) for n in walk(r))]
    if not any(r.name.endswith(': main') for r in selected):
        raise ValueError('no main thread')
    return selected


def walk(node):
    yield node
    for child in node.children:
        yield from walk(child)


def height(node):
    return 1 + max(map(height, node.children), default=0)


def render(roots, label):
    width, row = 1920, 22
    size = 92 + sum(58 + row * height(r) for r in roots)
    yield f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{size}" viewBox="0 0 {width} {size}">'
    yield '<style>text{font:14px monospace;fill:#142238} .heading{font:bold 20px sans-serif}g:hover rect{stroke:#142238;stroke-width:2}</style>'
    yield '<rect width="100%" height="100%" fill="#f5f7fb"/>'
    yield f'<text class="heading" x="20" y="32">GNSScope · {escape(label)} · replay</text>'
    yield '<text x="20" y="58">Inclusive samples per thread (including waits) · stacks grow upwards · hover for counts · orange = GNSScope / loading · blue = waits</text>'
    y = 84
    for root in roots:
        yield f'<text class="heading" x="20" y="{y+18}">{escape(root.name)} · {root.count} samples</text>'
        y += 32 + row * height(root)

        def draw(node, offset, level):
            scale = (width - 40) / root.count
            x, top = 20 + scale * offset, y - row * (level + 1)
            w = scale * node.count
            hot = re.search('gnsscope|Archive|replay|serde|sqlite', node.name)
            wait = re.search('wait|sleep|semaphore|mach_msg', node.name, re.I)
            hue = 206 if wait else 27 if hot else 155
            color = f'hsl({hue},70%,{72 + level % 4 * 4}%)'
            yield f'<g><title>{escape(node.name)} · {node.count} samples ({node.count/root.count:.2%})</title>'
            yield f'<rect x="{x:.2f}" y="{top}" width="{max(0.1,w-0.6):.2f}" height="21" fill="{color}"/>'
            length = int((w - 8) / 8.6)
            if length >= 3:
                short = node.name if len(node.name) <= length else '…' + node.name[1-length:]
                yield f'<text x="{x+4:.2f}" y="{top+15}">{escape(short)}</text>'
            yield '</g>'
            if sum(c.count for c in node.children) > node.count:
                raise ValueError('child samples exceed parent')
            for child in node.children:
                yield from draw(child, offset, level + 1)
                offset += child.count

        yield from draw(root, 0, 0)
        y += 26
    yield '</svg>'


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('sample', type=Path)
    parser.add_argument('svg', type=Path)
    args = parser.parse_args()
    threads = parse(args.sample.read_text())
    svg = '\n'.join(render(threads, args.sample.name.split('.')[0]))
    with args.svg.open('x', encoding='utf-8') as output:
        print(svg, file=output)
    for thread in threads:
        print(thread.name, thread.count, 'samples', height(thread), 'levels')
