import { useLayoutEffect } from 'react'
import { colourOf, kitLeases, type HostConnection, type KitEngine, type KitTool, type Strings } from '@kition/sdk/editor'
import * as dispatch from './leaseDispatch'
import type { LeaseKit, Refusal } from './leaseDispatch'
import type { Params } from './leaseScopes'
import type { PhotoInfo } from './photo'

export { sceneOf } from './leaseDispatch'
export type { PhotoScene } from './leaseScopes'

type Holder = Refusal['holder']

/** A notice naming who holds the lease, in their colour where the host shows one. */
function tell(host: HostConnection, holder: Holder, level: 'info' | 'warning', title: string) {
  const coloured = holder && (holder.color || host.init.capabilities.includes('notice-color'))
  host.notify(coloured ? { level, title, color: colourOf(holder.principalId, holder.color) } : { level, title })
}

/** The SDK's leases, and the person's notice of a refusal in the editor's words. */
export function photoLeaseKit(t: Strings): LeaseKit {
  return {
    kitLeases,
    refused(host: HostConnection, refusal: Refusal, lost: boolean) {
      const name = refusal.holder?.name
      if (refusal.reason === 'held') {
        const title = lost ? (name ? t('lease.lost', { name }) : t('lease.lostSomeone')) : name ? t('lease.held', { name }) : t('lease.heldSomeone')
        tell(host, refusal.holder, 'info', title)
      } else if (refusal.reason === 'unavailable') {
        tell(host, null, 'warning', t(lost ? 'lease.lostUnreachable' : 'lease.unreachable'))
      } else if (refusal.reason === 'unscoped') {
        tell(host, null, 'info', t('lease.unscoped'))
      }
    },
  }
}

type Agent = Parameters<KitEngine['execute']>[3]

export function reserve(kit: LeaseKit, host: HostConnection, doc: KitEngine, command: string, params: Params, info: PhotoInfo | null, agent?: Agent) {
  return dispatch.reserve(kit, host, doc, command, params, info, agent)
}

export function editLeases(kit: LeaseKit, host: HostConnection, doc: KitEngine, info: () => PhotoInfo | null) {
  return dispatch.editLeases(kit, host, doc, info)
}

/** Both the SDK session's commands and its live agent use the open engine's execute port. */
export function usePhotoCommandLeases(kit: LeaseKit, host: HostConnection, doc: KitEngine | null, info: React.RefObject<PhotoInfo | null>) {
  useLayoutEffect(() => {
    if (!doc || host.readOnly || !kit.kitLeases(host).available) return
    const execute = doc.execute.bind(doc)
    const mutations = doc.commands().then(commands => new Set(commands.filter(c => c.mutates).map(c => c.id)))
    doc.execute = async (command, params = {}, origin, agent) => {
      const run = dispatch.leasedExecute<string>(kit, host, doc, async id => (await mutations).has(id), () => info.current, (id, p) => execute(id, p, origin, agent))
      return run(command, params, agent)
    }
    return () => { doc.execute = execute }
  }, [kit, doc, host, info])
}

export function leasedGesture(kit: LeaseKit, tool: KitTool, host: HostConnection, doc: KitEngine | null, info: () => PhotoInfo | null, action: (p: Parameters<KitTool['begin']>[0]) => Promise<[string, Params] | null>): KitTool {
  return dispatch.leasedGesture(kit, tool, host, doc, info, action)
}
