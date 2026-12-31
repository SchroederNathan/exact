let count = 1;

export function readCounter(): string {
  return `count:${count}`;
}

export function bumpOne(): string {
  count += 1;
  return `bumped:${count}`;
}

export function bumpAll(): string {
  count += 1;
  return `bumped-all:${count}`;
}
