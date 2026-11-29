import {invoke} from '@tauri-apps/api/core'
import type {AssetRef,CompareKind,CompareSession,Side,TextDocument} from '../contracts'
import {newSession,metadataSignature} from './workspace'
import {readText} from './bridge'
import {decodeBatchManifest} from './batch-manifest'
export interface OpenTarget{path:string;kind:CompareKind;format:'json'|'yaml'|'xml'|null}
export const takeOpenRequests=()=>invoke<string[][]>('take_open_requests')
export const classifyOpenPath=(path:string)=>invoke<OpenTarget>('classify_open_path',{path})
export async function readBatchManifest(path:string){return decodeBatchManifest(JSON.stringify(await invoke('load_batch_manifest',{path})))}
export function groupOpenTargets(targets:OpenTarget[]):OpenTarget[][]{
  const groups:OpenTarget[][]=[]
  for(const target of targets){
    const last=groups.at(-1)
    if(last&&last.length===1&&target.kind!=='batch'&&last[0].kind===target.kind&&last[0].format===target.format)last.push(target)
    else groups.push([target])
  }
  return groups
}
function setText(s:CompareSession,side:Side,doc:TextDocument){
  s[side]=doc
  if(side==='left'){s.savedLeft=doc.content;s.savedLeftMetadata=metadataSignature(doc)}
  else{s.savedRight=doc.content;s.savedRightMetadata=metadataSignature(doc)}
}
export async function openNativeGroup(group:OpenTarget[]):Promise<CompareSession>{
  const first=group[0]
  if(!first||group.length>2)throw Error('Invalid file-open group.')
  const s=newSession(first.kind)
  if(first.kind==='batch'){
    s.batchItems=await readBatchManifest(first.path)
    s.title=first.path.split(/[/\\]/).at(-1)||''
    return s
  }
  if(first.kind==='folder'){
    s.leftRoot=first.path;s.rightRoot=group[1]?.path||''
    return s
  }
  if(first.kind==='text'||first.kind==='structured'){
    if(first.format)s.structuredOptions.format=first.format
    try{
      const docs=await Promise.all(group.map(target=>readText(target.path)))
      for(let i=0;i<docs.length;i++)setText(s,i===0?'left':'right',docs[i])
      return s
    }catch(e){
      if(first.kind!=='text'||!/Invalid UTF-8 data|NUL bytes/i.test(String(e)))throw e
      // Unknown non-UTF-8 input can still be inspected as raw bytes.
      const binary=newSession('binary')
      for(let i=0;i<group.length;i++)binary.assetSources![i===0?'left':'right']=await invoke<AssetRef>('inspect_asset',{path:group[i].path})
      return binary
    }
  }
  for(let i=0;i<group.length;i++)s.assetSources![i===0?'left':'right']=await invoke<AssetRef>('inspect_asset',{path:group[i].path})
  return s
}
