/** Making room on a disk for Helox: the sums, apart from the page that shows them. */

export type Partition = { number: number; name: string; first: number; sectors: number; bytes: number; efi: boolean; holds: string; /** Its shrinking stopped halfway, as in a power cut. */ interrupted?: boolean };
export type Free = { first: number; sectors: number; bytes: number; enough: boolean };
export type DiskInfo = { path: string; bytes?: number; partitions?: Partition[]; free?: Free[]; least?: number; unusable?: string };
/** What the installer found on looking into another system's partition. */
/** `moves`: room is made by moving files (ext4), not only by giving up the unused end (btrfs). */
export type Look = { bytes?: number; least?: number; in_use?: number; moves?: boolean; refused?: string; why?: string };

export const SECTOR = 512;
export const GB = 1024 * 1024 * 1024;
/** A megabyte in sectors: partitions begin and end on one. */
export const ALIGN = 2048;

/** The whole gigabytes that can be taken from a partition, after what the installer found in it. */
export function mostToFree(partition: Partition, look: Look): number {
  if (look.refused || look.least === undefined) return 0;
  return Math.max(0, Math.floor((partition.bytes - look.least) / GB));
}

/** How much is proposed: what Helox does well with, and never more than half of what the other system can give, if that is enough. */
export function toOffer(partition: Partition, look: Look, least = 3 * GB): number {
  const most = mostToFree(partition, look);
  return Math.min(most, Math.max(Math.ceil(least / GB), Math.min(Math.floor(most / 2), 64)));
}

/** What was typed, kept between nothing and the most: what the picture of the disk can show. */
export function within(gigabytes: number, most: number): number {
  return Number.isFinite(gigabytes) ? Math.min(Math.max(gigabytes, 0), most) : 0;
}

/** How many sectors a partition keeps when so many gigabytes are taken from its end, which then is on a megabyte. */
export function sectorsLeft(partition: Partition, gigabytes: number): number {
  const end = partition.first + partition.sectors - (gigabytes * GB) / SECTOR;
  return Math.floor(end / ALIGN) * ALIGN - partition.first;
}

export type Piece = { key: string; bytes: number; kind: "efi" | "theirs" | "chosen" | "free" };

/** The disk from its beginning to its end, as pieces; `left` is what the partition chosen would keep, 0 for none of it. */
export function pieces(disk: DiskInfo, chosen?: Partition, left?: number): Piece[] {
  const all: { first: number; sectors: number; kind: Piece["kind"] }[] = [
    ...(disk.partitions ?? []).map((partition) => {
      const mine = partition.number === chosen?.number;
      return { first: partition.first, sectors: mine && left !== undefined ? left : partition.sectors, kind: partition.efi ? ("efi" as const) : mine ? ("chosen" as const) : ("theirs" as const) };
    }),
    ...(disk.free ?? []).map((free) => ({ first: free.first, sectors: free.sectors, kind: "free" as const })),
  ].filter((piece) => piece.sectors > 0);
  if (chosen && left !== undefined && left < chosen.sectors) all.push({ first: chosen.first + left, sectors: chosen.sectors - left, kind: "free" });
  all.sort((a, b) => a.first - b.first);
  const joined: Piece[] = [];
  let end = -1;
  for (const { first, sectors, kind } of all) {
    const last = joined.at(-1);
    // Two free stretches that touch are one, as the disk will have it.
    if (last && kind === "free" && last.kind === "free" && first - end < ALIGN) last.bytes += sectors * SECTOR;
    else joined.push({ key: `${first}`, bytes: sectors * SECTOR, kind });
    end = first + sectors;
  }
  return joined;
}
