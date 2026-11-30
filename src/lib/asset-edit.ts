import type {AssetRef,BytePatch,TableCell,TableSheet} from '../contracts'
import {getCell,tableWidth,type ColumnPair,type RowPair} from './table-diff'
export const sameAsset=(a:AssetRef|undefined,b:AssetRef)=>!!a&&a.path===b.path&&a.name===b.name&&a.modified===b.modified&&a.size===b.size
export function patchBytes(patches:BytePatch[],offset:number,original:Uint8Array,replacement:Uint8Array):BytePatch[]{
  if(!Number.isSafeInteger(offset)||offset<0||original.length!==replacement.length||!Number.isSafeInteger(offset+original.length))throw Error('Invalid binary edit range.')
  const map=new Map(patches.map(p=>[p.offset,p]))
  for(let i=0;i<original.length;i++){
    const at=offset+i,before=original[i],after=replacement[i]
    const previous=map.get(at)
    if(previous&&previous.before!==before)throw Error('Original bytes changed. Open the source again.')
    if(before===after)map.delete(at)
    else map.set(at,{offset:at,before,after})
  }
  return Array.from(map.values()).sort((a,b)=>a.offset-b.offset)
}
export function overlayBytes(raw:Uint8Array,offset:number,patches:BytePatch[]):Uint8Array{
  if(!patches.length)return raw
  // Binary search avoids walking all edited bytes every time a page is drawn.
  let low=0,high=patches.length
  while(low<high){const mid=Math.floor((low+high)/2);if(patches[mid].offset<offset)low=mid+1;else high=mid}
  const bytes=raw.slice()
  for(let i=low;i<patches.length&&patches[i].offset<offset+raw.length;i++){
    const p=patches[i],local=p.offset-offset
    if(raw[local]!==p.before)throw Error('Original bytes changed. Open the source again.')
    bytes[local]=p.after
  }
  return bytes
}
export const cell=(value:string):TableCell=>({kind:'string',value})
export function detachTable(sheet:TableSheet):TableSheet{
  return {rowStart:sheet.rowStart,colStart:sheet.colStart,rows:sheet.rows.map(r=>r.map(c=>cell(c?.value??'')))}
}
export function editCell(sheet:TableSheet,row:number,column:number,value:string):TableSheet{
  row-=sheet.rowStart;column-=sheet.colStart
  if(!Number.isSafeInteger(row)||row<0||row>=sheet.rows.length||!Number.isSafeInteger(column)||column<0||column>=tableWidth(sheet)||value.includes('\0'))throw Error('Invalid table cell.')
  const rows=sheet.rows.slice(),next=rows[row].slice()
  while(next.length<=column)next.push(cell(''))
  next[column]=cell(value);rows[row]=next
  return {...sheet,rows}
}
export function appendRow(sheet:TableSheet):TableSheet{
  return {...sheet,rows:[...sheet.rows,Array.from({length:Math.max(1,tableWidth(sheet))},()=>cell(''))]}
}
export function removeRow(sheet:TableSheet,row:number,header:boolean):TableSheet{
  row-=sheet.rowStart
  if(row<Number(header)||row>=sheet.rows.length||!Number.isSafeInteger(row))throw Error('Choose a data row to remove.')
  return {...sheet,rows:sheet.rows.filter((_,i)=>i!==row)}
}
// Merge using the compared column coordinates, not display order or key text.
// Existing unmatched target fields are kept. A missing target row is appended
// only when every target column has a counterpart; no guessed mappings.
export function mergeRow(sheet:TableSheet,source:TableSheet,row:RowPair,columns:ColumnPair[],side:'left'|'right'):TableSheet{
  const other=side==='left'?'right':'left'
  const dest=row[side],src=row[other]
  if(src===null)throw Error('The opposite row is absent.')
  const mapped=columns.filter(c=>c[side]!==null&&c[other]!==null)
  if(!mapped.length)throw Error('No matching columns.')
  if(dest===null&&columns.some(c=>c[side]!==null&&c[other]===null))throw Error('The new row has unmapped target columns.')
  const next=dest===null?appendRow(sheet):sheet
  const target=dest===null?next.rows.length-1:dest-next.rowStart
  if(target<0||target>=next.rows.length)throw Error('Invalid target row.')
  const rows=next.rows.slice(),cells=rows[target].slice(),width=tableWidth(next)
  for(const c of mapped){
    const column=c[side]!-next.colStart,v=getCell(source,src,c[other])
    if(v===null)continue
    if(column<0||column>=width||v.value.includes('\0'))throw Error('Invalid mapped cell.')
    while(cells.length<=column)cells.push(cell(''))
    cells[column]=cell(v.value)
  }
  rows[target]=cells;return {...next,rows}
}
export function serializeTable(sheet:TableSheet,delimiter:string):string{
  if(![',','\t',';','|'].includes(delimiter))throw Error('Invalid output delimiter.')
  const quote=(v:string)=>{if(v.includes('\0'))throw Error('Table contains NUL characters.');return v.includes(delimiter)||/["\r\n]/.test(v)||v===''?'"'+v.replaceAll('"','""')+'"':v}
  // Empty fields are quoted, so a single empty cell is not an empty file.
  return sheet.rows.map(r=>(r.length?r:[cell('')]).map(c=>quote(c?.value??'')).join(delimiter)).join('\r\n')+(sheet.rows.length?'\r\n':'')
}
export function formulaLike(sheet:TableSheet):boolean{
  return sheet.rows.some(r=>r.some(c=>!!c&&/^[\s\u0000-\u001f]*[=+\-@]/.test(c.value)))
}
