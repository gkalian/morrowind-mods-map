import type { Location } from './locations'
import type { PluginSet } from './manifest'

/**
 * Switches a Plugin Set on or off. A Replacement Set is shown alone: switching it on switches
 * every other set off, and switching any other set on switches it off. With no Replacement Set
 * on, the locked sets are always on.
 */
export function switchSet(sets: PluginSet[], shown: Set<string>, id: string, on: boolean): void {
  const set = sets.find((candidate) => candidate.id === id)
  if (!set) return
  const restoreLocked = () => sets.forEach((other) => other.locked && shown.add(other.id))

  if (on && set.replaces) {
    shown.clear()
    shown.add(id)
  } else if (on) {
    const replacing = sets.filter((other) => other.replaces && shown.has(other.id))
    replacing.forEach((other) => shown.delete(other.id))
    if (replacing.length) restoreLocked()
    shown.add(id)
  } else if (!set.locked) {
    shown.delete(id)
    if (set.replaces) restoreLocked()
  }
}

/** The Plugin Sets on when the page opens: those in `wanted`, or each set's default without it. */
export function initialSets(sets: PluginSet[], wanted: Set<string> | null): Set<string> {
  const replacement = wanted && sets.find((set) => set.replaces && wanted.has(set.id))
  if (replacement) return new Set([replacement.id])
  return new Set(
    sets.filter((set) => !set.backdropFor && !set.replaces && (set.locked || (wanted ? wanted.has(set.id) : set.defaultOn))).map((set) => set.id),
  )
}

/**
 * Whether search should leave a Location out: a Replacement Set holds again the Locations of the
 * sets it replaces, so of each twin only the one that is on, or else the replaced set's, is offered.
 */
export function hiddenTwin(sets: PluginSet[], shown: Set<string>, all: Location[]): (location: Location) => boolean {
  const key = (location: Location) => `${location.kind}|${location.en}`
  const keys = new Map<string, Set<string>>()
  for (const location of all) {
    if (!keys.has(location.set.id)) keys.set(location.set.id, new Set())
    keys.get(location.set.id)!.add(key(location))
  }
  const replacements = sets.filter((set) => set.replaces)
  return (location) => {
    if (location.set.replaces) {
      if (shown.has(location.set.id)) return false
      return location.set.replaces.some((id) => keys.get(id)?.has(key(location)))
    }
    // A Location of a replaced set gives way while a set that replaces it and has its twin is on.
    return replacements.some((set) => shown.has(set.id) && set.replaces!.includes(location.set.id) && keys.get(set.id)?.has(key(location)))
  }
}
