import { describe, expect, it } from 'vitest'
import { patchBytes, overlayBytes, detachTable, editCell, appendRow, removeRow, mergeRow, serializeTable, formulaLike } from '../src/lib/asset-edit'
import { parseDelimited, compareTables } from '../src/lib/table-diff'
import { newSession, defaultPreferences, decodeWorkspace, isDirty } from '../src/lib/workspace'
import type { AssetRef, TableSheet } from '../src/contracts'

describe('binary sparse drafts',()=>{
  it('keeps original preimages, overlays cross-page offsets, removes reverted bytes and sorts',()=>{
    const p=patchBytes([],4095,Uint8Array.of(1,2,3),Uint8Array.of(9,2,7))
    expect(p).toEqual([{offset:4095,before:1,after:9},{offset:4097,before:3,after:7}])
    expect(overlayBytes(Uint8Array.of(2,3,4),4096,p)).toEqual(Uint8Array.of(2,7,4))
    const q=patchBytes(p,4095,Uint8Array.of(1),Uint8Array.of(1))
    expect(q).toEqual([{offset:4097,before:3,after:7}])
    expect(()=>patchBytes(p,4095,Uint8Array.of(8),Uint8Array.of(2))).toThrow('Original bytes changed')
    expect(()=>overlayBytes(Uint8Array.of(8),4097,p)).toThrow('Original bytes changed')
  })
  it('roundtrips a draft, protects unsaved changes and refuses malformed offsets',()=>{
    const s=newSession('binary')
    const source:AssetRef={path:'/tmp/source.bin',name:'source.bin',size:5,modified:'123'}
    s.assetSources!.left=source
    s.assetSettings!.binaryDraft={side:'left',source,fingerprint:'a'.repeat(64),patches:[{offset:2,before:1,after:9}],dirty:true}
    const w={version:1,sessions:[s],activeId:s.id,preferences:defaultPreferences,savedSessions:[]}
    const restored=decodeWorkspace(JSON.stringify(w)).sessions[0]
    expect(restored.assetSettings!.binaryDraft!.patches).toEqual(s.assetSettings!.binaryDraft!.patches)
    expect(isDirty(restored)).toBe(true)
    s.assetSettings!.binaryDraft!.patches[0].offset=5
    expect(()=>decodeWorkspace(JSON.stringify(w))).toThrow()
  })
})
describe('table value drafts',()=>{
  const options={header:true,columnMode:'header' as const,rowMode:'key' as const,keyColumn:'header:id',ignoreType:true}
  it('merges cells/rows by key and header, including a right-only row, without mutating the input',()=>{
    const original=parseDelimited('id,name,n\r\n1,a,7\r\n2,b,8',',')
    const source=parseDelimited('name,id,n\r\nb,2,10\r\nd,4,11',',')
    let draft=detachTable(original)
    let result=compareTables(draft,source,options)
    draft=mergeRow(draft,source,result.rows.find(r=>r.key==='2')!,result.columns,'left')
    expect(draft.rows[2].map(c=>c?.value)).toEqual(['2','b','10'])
    result=compareTables(draft,source,options)
    draft=mergeRow(draft,source,result.rows.find(r=>r.key==='4')!,result.columns,'left')
    expect(draft.rows[3].map(c=>c?.value)).toEqual(['4','d','11'])
    draft=editCell(draft,1,1,'quoted,"line"\r\nsecond')
    draft=removeRow(draft,2,true)
    expect(original.rows[2][2]?.value).toBe('8')
    const csv=serializeTable(draft,',')
    expect(parseDelimited(csv,',')).toEqual(draft)
    expect(()=>removeRow(draft,0,true)).toThrow()
  })
  it('preserves nonzero sheet coordinates in editing, quotes empty fields and warns on formula-like values',()=>{
    const sheet:TableSheet={rowStart:3,colStart:2,rows:[[{kind:'integer',value:'123'},null]]}
    const d=editCell(detachTable(sheet),3,3,'=1+1')
    expect(d.rows[0][1]?.value).toBe('=1+1')
    expect(formulaLike(d)).toBe(true)
    expect(parseDelimited(serializeTable(appendRow(d),'\t'),'\t').rows[1].map(c=>c?.value)).toEqual(['',''])
    expect(sheet.rows[0][1]).toBeNull()
    expect(()=>editCell(d,0,0,'wrong')).toThrow()
  })
  it('refuses to append an unmapped row and retains a detached result across restart',()=>{
    const left=parseDelimited('id,name,extra\n1,a,x',',')
    const right=parseDelimited('id,name\n2,b',',')
    const result=compareTables(left,right,options)
    expect(()=>mergeRow(left,right,result.rows.find(r=>r.key==='2')!,result.columns,'left')).toThrow('unmapped')
    const s=newSession('table')
    s.assetSettings!.tableDraft={side:'left',sheet:detachTable(left),sourceName:'left.csv',dirty:true}
    const w={version:1,sessions:[s],activeId:s.id,preferences:defaultPreferences,savedSessions:[]}
    const restored=decodeWorkspace(JSON.stringify(w)).sessions[0]
    expect(restored.assetSettings!.tableDraft!.sheet).toEqual(left)
    expect(isDirty(restored)).toBe(true)
  })
})
