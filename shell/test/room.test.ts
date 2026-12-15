import assert from "node:assert/strict";
import { test } from "node:test";

import { ALIGN, GB, mostToFree, pieces, sectorsLeft, toOffer, within, type DiskInfo, type Partition } from "../src/apps/installer/room.ts";

// The disk of the PC this was made for, as it was before Helox.
const efi: Partition = { number: 1, name: "EFI System Partition", first: 2048, sectors: 1228800, bytes: 1228800 * 512, efi: true, holds: "FAT" };
const fedora: Partition = { number: 3, name: "", first: 5425152, sectors: 1948096512, bytes: 1948096512 * 512, efi: false, holds: "btrfs" };
const disk: DiskInfo = { path: "/scheme/disk.x/1", partitions: [efi, fedora], free: [] };

test("what can be taken is in whole gigabytes, and nothing where the installer refuses", () => {
  assert.equal(mostToFree(fedora, { least: fedora.bytes - 10.9 * GB }), 10);
  assert.equal(mostToFree(fedora, { least: fedora.bytes }), 0);
  assert.equal(mostToFree(fedora, { refused: "unclean" }), 0);
  assert.equal(mostToFree(fedora, {}), 0);
});

test("half of it at most is proposed, if that is enough for Helox", () => {
  const giving = (gigabytes: number) => ({ least: fedora.bytes - gigabytes * GB });
  assert.deepEqual([400, 40, 7, 5, 3].map((most) => toOffer(fedora, giving(most))), [64, 20, 3, 3, 3]);
  assert.equal(toOffer(fedora, giving(2)), 2);
});

test("the partition ends on a megabyte and gives at least what was asked", () => {
  for (const odd of [0, 1, 2047]) {
    const partition = { ...fedora, sectors: fedora.sectors + odd };
    const left = sectorsLeft(partition, 31);
    assert.equal((partition.first + left) % ALIGN, 0);
    const given = partition.sectors - left;
    assert.ok(given >= (31 * GB) / 512 && given < (31 * GB) / 512 + ALIGN, `${given}`);
  }
});

test("the picture of the disk before and after", () => {
  assert.deepEqual(pieces(disk, fedora).map((piece) => piece.kind), ["efi", "chosen"]);
  const left = sectorsLeft(fedora, 31);
  const after = pieces(disk, fedora, left);
  assert.deepEqual(after.map((piece) => piece.kind), ["efi", "chosen", "free"]);
  assert.equal(after[1]!.bytes + after[2]!.bytes, fedora.bytes);
  // A free stretch that was there already, right after it, is one with the new one; and a partition taken out whole.
  const more: DiskInfo = { ...disk, free: [{ first: fedora.first + fedora.sectors, sectors: 4096, bytes: 4096 * 512, enough: false }] };
  assert.deepEqual(pieces(more, fedora, left).map((piece) => piece.kind), ["efi", "chosen", "free"]);
  assert.deepEqual(pieces(more, fedora, 0).map((piece) => piece.kind), ["efi", "free"]);
});

test("a size typed outside what can be freed still gives a picture that can be", () => {
  const most = mostToFree(fedora, { least: 100 * GB });
  for (const typed of [-5, 0, 31, most, most + 1, 99999, NaN]) {
    const after = pieces(disk, fedora, sectorsLeft(fedora, within(typed, most)));
    assert.deepEqual(after.map((piece) => piece.kind).slice(0, 2), ["efi", "chosen"], `${typed}`);
    assert.equal(after.reduce((sum, piece) => sum + piece.bytes, 0), efi.bytes + fedora.bytes, `${typed}`);
  }
});
