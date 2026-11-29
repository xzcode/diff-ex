import type { BatchItem } from '../contracts'

const kinds=['text','structured','binary','folder','archive','document','git']
const keys=['id','kind','left','right','format','leftRevision','rightRevision','encoding','textOptions','structuredOptions','directoryOptions']
const optionalStrings=['leftRevision','rightRevision','encoding']
const optionalOptions=['textOptions','structuredOptions','directoryOptions']
const isObject=(v:unknown):v is Record<string,unknown>=>!!v&&typeof v==='object'&&!Array.isArray(v)
export function validBatchItem(v:unknown):v is BatchItem{
  if(!isObject(v)||Object.keys(v).some(k=>!keys.includes(k)))return false
  return typeof v.id==='string'&&!!v.id.trim()&&typeof v.kind==='string'&&kinds.includes(v.kind)&&
    typeof v.left==='string'&&typeof v.right==='string'&&
    (v.format==null||typeof v.format==='string'&&['json','yaml','xml'].includes(v.format))&&
    optionalStrings.every(k=>v[k]==null||typeof v[k]==='string')&&
    optionalOptions.every(k=>v[k]==null||isObject(v[k]))
}
export function decodeBatchManifest(text:string):BatchItem[]{
  const v:unknown=JSON.parse(text)
  if(!isObject(v)||v.version!==1||!Array.isArray(v.tasks)||!v.tasks.every(validBatchItem)||
    new Set(v.tasks.map(t=>t.id)).size!==v.tasks.length){
    throw new Error('Invalid or unsupported Diff EX batch manifest.')
  }
  // Rust represents absent optional properties as null. Keep all recognized
  // comparison options; never silently discard CLI settings during import.
  return v.tasks.map(task=>Object.fromEntries(Object.entries(task).filter(([,value])=>value!=null)) as unknown as BatchItem)
}
