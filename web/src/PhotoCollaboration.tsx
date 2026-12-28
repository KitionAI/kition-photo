import { useEffect, useState } from 'react'
import { CollaborationOverlay, useKitEditor, usePresence, type CollaborationLocate, type KitCanvasView, type KitPresenceCaret, type KitPresenceRange } from '@kition/base/editor'
import { sceneOf, type PhotoScene } from './collaborationLeases'
import { useLive, type Live } from './panels/live'
import type { PhotoInfo } from './photo'
import type { TypeSession, TypeInfo } from './type/session'
import { docToLine, rangeQuads, type Affine, type Point } from './type/text'

type Rect = { x: number; y: number; width: number; height: number }
type TextTarget = KitPresenceCaret | KitPresenceRange
function bounds(points: readonly Point[]): Rect {
  const xs = points.map(p => p.x), ys = points.map(p => p.y)
  return { x: Math.min(...xs), y: Math.min(...ys), width: Math.max(...xs) - Math.min(...xs), height: Math.max(...ys) - Math.min(...ys) }
}
export function PhotoCollaboration({ info, views, editing }: { info: PhotoInfo | null; views: Live<KitCanvasView | null>; editing: TypeSession }) {
  const { host, session, query } = useKitEditor()
  const view = useLive(views), edit = useLive(editing.view)
  const doc = session.doc, revision = session.change.revision
  const [scene, setScene] = useState<PhotoScene | null>(null)
  useEffect(() => {
    let current = true
    // A read-only document (a viewer's, a commenter's) answers no scene: no one's place is drawn.
    if (doc) void sceneOf(doc).then(s => { if (current) setScene(s) }, () => { if (current) setScene(null) })
    return () => { current = false }
  }, [doc, revision])
  const liveLayers = scene?.layers ?? []
  const selection = (info?.layers ?? []).filter(l => l.selected || l.id === info?.activeLayer).flatMap(l => liveLayers.find(n => n.local === l.id)?.id ?? [])
  const body = liveLayers.find(l => l.local === edit?.layer)?.text
  const ends = editing.endpoints
  const caret = body && ends ? { object: body, field: 'content', offset: ends.focus } : undefined
  const range = caret && ends ? { anchor: { ...caret, offset: ends.anchor }, focus: caret } : undefined
  const { peers } = usePresence(host, { selection, caret, textRange: range })
  const [text, setText] = useState<Map<string, Rect[]>>(new Map())
  useEffect(() => {
    let current = true
    async function locateText(target: TextTarget): Promise<Rect[]> {
      const a = 'anchor' in target ? target.anchor : target, b = 'focus' in target ? target.focus : a
      const layer = scene?.layers.find(l => l.text === a.object || l.id === a.object)
      if (!layer?.text || a.object !== b.object || !['text','content'].includes(a.field)) return []
      const segment = async (index: number) => {
        const hit = await query<{segment: [number,number][]}>('text.caret', { layer: layer.local, index })
        return hit?.segment?.map(([x,y]) => ({x,y})) ?? []
      }
      const start = Math.min(a.offset,b.offset), end = Math.max(a.offset,b.offset)
      const left = await segment(start)
      if (!left.length) return []
      if (start === end) return [bounds(left)]
      const layout = await query<TypeInfo>('text.info', {layer: layer.local})
      const right = await segment(end)
      if (!layout || !right.length) return []
      const matrix = layout.transform as unknown as Affine, vertical = layout.orientation === 'vertical'
      const xAt = (index: number) => {
        const p = index === start ? left[0] : right[0]
        return docToLine(matrix, vertical, p.x, p.y).x
      }
      return rangeQuads(layout.text, layout.lines, [start,end], xAt, matrix, vertical, 2).map(bounds)
    }
    const targets = peers.flatMap(p => [p.caret ?? p.textRange?.focus, p.textRange].filter((t): t is TextTarget => !!t))
    void Promise.all(targets.map(async t => [JSON.stringify(t), await locateText(t)] as const)).then(entries => { if (current) setText(new Map(entries)) })
    return () => { current = false }
  }, [peers, scene, query])
  const locate: CollaborationLocate = target => {
    if (!view || !info || !scene) return null
    const screen = (r: Rect): Rect => ({ x: (r.x - view.x)*view.zoom, y: (r.y - view.y)*view.zoom, width: Math.max(2,r.width*view.zoom), height: Math.max(2,r.height*view.zoom) })
    if (typeof target !== 'string') return text.get(JSON.stringify(target))?.map(screen) ?? null
    const id = target.replace(/^(layer|surface|object):/, '').replace(/^order:(.*):[^:]+$/, '$1')
    const canvas = {x:0,y:0,width:info.width,height:info.height}
    if (id === '*' || id === scene.root) return screen(canvas)
    const layer = scene.layers.find(l => l.id === id || l.text === id || l.mask === id || l.styles.includes(id) || l.frames.includes(id))
    if (layer) {
      const row = info.layers.find(l => l.id === layer.local)
      const box = row?.bounds
      if (box && box[2] > 0 && box[3] > 0) return screen({x:box[0],y:box[1],width:box[2],height:box[3]})
      if (row?.visible && row.background) return screen(canvas)
      return null
    }
    const resource = Object.values(scene.lists).flat().find(r => r.id === id || r.surface === id)
    if (resource?.surface) return screen(canvas)
    if (Array.isArray(resource?.position)) return screen({x:resource.position[0], y:resource.position[1],width:12,height:12})
    return null
  }
  return <CollaborationOverlay locate={locate}/>
}
