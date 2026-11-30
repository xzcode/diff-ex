<script setup lang="ts">
import {computed,onBeforeUnmount,ref,shallowRef,watch} from 'vue'
import {invoke} from '@tauri-apps/api/core'
import {overlayBytes,patchBytes,sameAsset} from '../lib/asset-edit'
import {ArrowDownToLine,ChevronLeft,ChevronRight,ScanLine,Square} from 'lucide-vue-next'
import type {AssetSettings,BinaryDraft,BinaryStats,BytePatch,Language,Side} from '../contracts'
import {type AssetReader,emptyStats,countBytes,scanBytes} from '../lib/asset-io'
import {cancelJob,isDesktop,chooseSavePath,confirmAction,activeSyncJobs} from '../lib/bridge'
import {translate} from '../lib/i18n'
const props=defineProps<{left?:AssetReader;right?:AssetReader;language:Language;settings:AssetSettings}>()
const emit=defineEmits<{'update-settings':[patch:Partial<AssetSettings>]}>()
const t=(key:string,...args:(string|number)[])=>translate(props.language,key,...args)
const rawLeft=shallowRef<Uint8Array>(new Uint8Array()),rawRight=shallowRef<Uint8Array>(new Uint8Array())
const draft=computed(()=>props.settings.binaryDraft??null)
const editSide=ref<Side>('left'),address=ref<number>(),byteText=ref(''),editBusy=ref(false),editError=ref(''),exportNotice=ref('')
const history=shallowRef<BinaryDraft[]>([]),future=shallowRef<BinaryDraft[]>([])
let editJob='',alive=true
const reader=(side:Side)=>side==='left'?props.left:props.right
const raw=(side:Side)=>side==='left'?rawLeft.value:rawRight.value
const matches=computed(()=>!!draft.value&&sameAsset(reader(draft.value.side)?.ref,draft.value.source))
const displayPages=computed(()=>{
  try{
    const d=draft.value
    if(!d)return {left:rawLeft.value,right:rawRight.value,error:''}
    if(!matches.value)return {left:rawLeft.value,right:rawRight.value,error:'Original file no longer matches the draft.'}
    return {left:d.side==='left'?overlayBytes(rawLeft.value,offset.value,d.patches):rawLeft.value,right:d.side==='right'?overlayBytes(rawRight.value,offset.value,d.patches):rawRight.value,error:''}
  }catch(e){return {left:rawLeft.value,right:rawRight.value,error:String(e)}}
})
const leftPage=computed(()=>displayPages.value.left),rightPage=computed(()=>displayPages.value.right)
const result=ref<BinaryStats>(),error=ref(''),scanError=ref(''),scanning=ref(false),loading=ref(false),scanned=ref(0)
const size=computed(()=>Math.max(props.left?.ref.size||0,props.right?.ref.size||0)),pageSize=computed(()=>props.settings.binaryPageSize)
const maxOffset=computed(()=>size.value?Math.floor((size.value-1)/pageSize.value)*pageSize.value:0)
const offset=computed(()=>Math.max(0,Math.min(maxOffset.value,Math.floor(props.settings.binaryOffset/pageSize.value)*pageSize.value)))
const hex=(n:number,width=2)=>n.toString(16).toUpperCase().padStart(width,'0')
const offsetText=ref('0')
watch(offset,n=>{offsetText.value='0x'+hex(n,8)},{immediate:true})
let pageEpoch=0,scanEpoch=0,jobId='',nativeJob=false
const paired=computed(()=>!!props.left&&!!props.right)
const pageRows=computed(()=>Array.from({length:Math.ceil(Math.max(leftPage.value.length,rightPage.value.length)/16)},(_,row)=>Array.from({length:16},(_,col)=>row*16+col)))
const pageStats=computed(()=>{const stats=emptyStats();countBytes(stats,leftPage.value,rightPage.value,offset.value);return stats})
function go(value:number){
  if(!Number.isSafeInteger(value)||value<0||value>Math.max(0,size.value-1)){error.value=t('Invalid offset');return}
  const at=Math.floor(value/pageSize.value)*pageSize.value
  error.value='';emit('update-settings',{binaryOffset:at});offsetText.value='0x'+hex(at,8)
}
function jump(){const value=offsetText.value.trim();if(!/^(?:0x[0-9a-f]+|[0-9]+)$/i.test(value)){error.value=t('Invalid offset');return}go(Number(value))}
function symbol(bytes:Uint8Array,index:number){const b=bytes[index];return b===undefined?' ':b>=32&&b<127?String.fromCharCode(b):'.'}
function kind(index:number,side:'left'|'right'){
  if(!paired.value)return ''
  const a=leftPage.value[index],b=rightPage.value[index]
  if(a===b)return ''
  if(a===undefined)return side==='right'?'added':'missing'
  if(b===undefined)return side==='left'?'removed':'missing'
  return 'changed'
}
async function loadPage(){
  const epoch=++pageEpoch;error.value='';loading.value=true;rawLeft.value=new Uint8Array();rawRight.value=new Uint8Array();address.value=undefined
  try{const [a,b]=await Promise.all([props.left?.read(offset.value,pageSize.value),props.right?.read(offset.value,pageSize.value)]);if(epoch===pageEpoch){rawLeft.value=a||new Uint8Array();rawRight.value=b||new Uint8Array()}}
  catch(e){if(epoch===pageEpoch)error.value=String(e)}
  finally{if(epoch===pageEpoch)loading.value=false}
}
function stop(){scanEpoch++;if(jobId&&nativeJob)void cancelJob(jobId).catch(()=>{});jobId='';nativeJob=false;scanning.value=false}
async function scan(){
  if(!props.left||!props.right||scanning.value||draft.value)return
  const epoch=++scanEpoch;scanning.value=true;scanned.value=0;result.value=undefined;scanError.value='';jobId=crypto.randomUUID();nativeJob=!!props.left.ref.path&&!!props.right.ref.path
  try{const r=await scanBytes(props.left,props.right,jobId,()=>epoch===scanEpoch,done=>{if(epoch===scanEpoch)scanned.value=done});if(epoch===scanEpoch){result.value=r;scanned.value=r.compared}}
  catch(e){if(epoch===scanEpoch)scanError.value=String(e)}
  finally{if(epoch===scanEpoch){scanning.value=false;jobId='';nativeJob=false}}
}
function replaceDraft(d:BinaryDraft|null){emit('update-settings',{binaryDraft:d})}
async function begin(){
  const side=editSide.value,source=reader(side)?.ref
  if(!isDesktop||!source?.path||draft.value||editBusy.value||loading.value)return
  stop();result.value=undefined;editError.value='';exportNotice.value='';editBusy.value=true;activeSyncJobs.value++;editJob=crypto.randomUUID()
  try{
    const hash=await invoke<string>('fingerprint_binary_asset',{asset:source,jobId:editJob})
    if(alive&&sameAsset(reader(side)?.ref,source)&&!draft.value){history.value=[];future.value=[];replaceDraft({side,source:{...source},fingerprint:hash,patches:[],dirty:false})}
  }catch(e){if(alive)editError.value=String(e)}finally{editBusy.value=false;editJob='';activeSyncJobs.value--}
}
function selectByte(side:Side,index:number){
  if(!draft.value||draft.value.side!==side||editBusy.value||loading.value||raw(side)[index]===undefined)return
  address.value=offset.value+index;byteText.value=hex((side==='left'?leftPage.value:rightPage.value)[index])
}
function applyPatches(patches:BytePatch[]){
  const d=draft.value;if(!d||editBusy.value||!matches.value)return
  if(JSON.stringify(patches)===JSON.stringify(d.patches))return
  history.value=[...history.value,d];future.value=[];replaceDraft({...d,patches,dirty:true});exportNotice.value=''
}
function updateByte(){
  const d=draft.value,at=address.value
  if(!d||at===undefined||!matches.value||editBusy.value||loading.value)return
  if(!/^[0-9a-f]{2}$/i.test(byteText.value)){editError.value=t('Enter exactly two hexadecimal digits.');return}
  const index=at-offset.value,before=raw(d.side)[index]
  if(before===undefined)return
  try{applyPatches(patchBytes(d.patches,at,Uint8Array.of(before),Uint8Array.of(parseInt(byteText.value,16))));editError.value=''}catch(e){editError.value=String(e)}
}
function copyPage(){
  const d=draft.value;if(!d||!matches.value||editBusy.value||loading.value||displayPages.value.error)return
  const from=d.side==='left'?rightPage.value:leftPage.value,to=raw(d.side)
  const length=Math.min(from.length,to.length)
  if(!length)return
  try{applyPatches(patchBytes(d.patches,offset.value,to.subarray(0,length),from.subarray(0,length)));address.value=undefined;editError.value=''}catch(e){editError.value=String(e)}
}
function undo(){const d=draft.value,p=history.value.at(-1);if(!d||!p||editBusy.value)return;history.value=history.value.slice(0,-1);future.value=[...future.value,d];replaceDraft({...p,dirty:true});address.value=undefined}
function redo(){const d=draft.value,p=future.value.at(-1);if(!d||!p||editBusy.value)return;future.value=future.value.slice(0,-1);history.value=[...history.value,d];replaceDraft({...p,dirty:true});address.value=undefined}
async function discard(){
  const d=draft.value;if(!d||editBusy.value)return
  if(d.dirty&&!await confirmAction(t('Discard draft?'),t('Discard draft')))return
  if(draft.value!==d||!alive||editBusy.value)return
  replaceDraft(null);history.value=[];future.value=[];address.value=undefined;editError.value='';exportNotice.value=''
}
async function exportCopy(){
  const d=draft.value;if(!d||!matches.value||editBusy.value||displayPages.value.error)return
  editBusy.value=true;activeSyncJobs.value++;editError.value='';exportNotice.value=''
  try{
    const name=d.source.name.replace(/\.[^.]+$/,'')+'-edited'+(d.source.name.match(/\.[^.]+$/)?.[0]||'.bin')
    const destination=await chooseSavePath(name)
    if(!destination||!alive||draft.value!==d)return
    editJob=crypto.randomUUID()
    await invoke('export_binary_copy',{asset:d.source,fingerprint:d.fingerprint,patches:d.patches,destination,jobId:editJob})
    if(alive&&draft.value===d){replaceDraft({...d,dirty:false});exportNotice.value=t('Saved {0}',destination)}
  }catch(e){if(alive)editError.value=String(e)}finally{editJob='';editBusy.value=false;activeSyncJobs.value--}
}
watch([()=>props.left,()=>props.right],()=>{stop();result.value=undefined;scanError.value=''})
watch(()=>!!draft.value,()=>{stop();result.value=undefined;address.value=undefined;if(!draft.value){history.value=[];future.value=[]}})

watch([()=>props.left,()=>props.right,offset,pageSize],loadPage,{immediate:true})
onBeforeUnmount(()=>{alive=false;pageEpoch++;stop();if(editJob)void cancelJob(editJob).catch(()=>{})})
</script>
<template>
  <section class="asset-module binary-workspace">
    <div class="panel-toolbar asset-tools">
      <button class="btn primary" :disabled="!paired||scanning||!!draft||editBusy" @click="scan"><ScanLine :size="16"/>{{ t('Scan whole file') }}</button>
      <button v-if="scanning" class="btn danger" @click="stop"><Square :size="13"/>{{ t('Cancel') }}</button>
      <label>{{ t('Offset') }} <input v-model="offsetText" class="offset-input" :aria-label="t('Offset')" @keydown.enter="jump"/></label>
      <button class="btn" :disabled="!size" @click="jump">{{ t('Go to') }}</button>
      <label>{{ t('Page size') }} <select :value="pageSize" @change="emit('update-settings',{binaryPageSize:Number(($event.target as HTMLSelectElement).value)})"><option v-for="n in [256,512,1024,4096]" :key="n" :value="n">{{ n }} B</option></select></label>
      <button class="btn-icon" :disabled="!offset" :title="t('Previous page')" @click="go(Math.max(0,offset-pageSize))"><ChevronLeft :size="18"/></button>
      <button class="btn-icon" :disabled="offset>=maxOffset" :title="t('Next page')" @click="go(offset+pageSize)"><ChevronRight :size="18"/></button>
    </div>
    <div class="notice">{{ t('Bytes are compared at the same offset. Edits preserve length and export a new file.') }}</div>
    <div class="panel-toolbar asset-tools">
      <template v-if="!draft">
        <label>{{ t('Edit draft') }} <select v-model="editSide"><option value="left">{{ t('LEFT') }}</option><option value="right">{{ t('RIGHT') }}</option></select></label>
        <button class="btn" :disabled="!isDesktop||!reader(editSide)?.ref.path||editBusy||loading" @click="begin">{{ t('Edit copy') }}</button>
        <span v-if="!isDesktop" class="muted">{{ t('Binary editing requires the desktop app.') }}</span>
      </template>
      <template v-else>
        <strong>{{ t('Edit draft') }} · {{ t(draft.side==='left'?'LEFT':'RIGHT') }} · {{ draft.patches.length }} B</strong>
        <button class="btn" :disabled="!matches||loading||editBusy||!!displayPages.error||!paired" @click="copyPage">{{ t('Copy opposite page') }}</button>
        <button class="btn" :disabled="!history.length||editBusy" @click="undo">{{ t('Undo') }}</button>
        <button class="btn" :disabled="!future.length||editBusy" @click="redo">{{ t('Redo') }}</button>
        <button class="btn primary" :disabled="!matches||editBusy||!!displayPages.error" @click="exportCopy">{{ t('Export new file') }}</button>
        <button class="btn" :disabled="editBusy" @click="discard">{{ t('Discard draft') }}</button>
      </template>
      <button v-if="editBusy&&editJob" class="btn danger" @click="cancelJob(editJob).catch(()=>{})">{{ t('Cancel') }}</button>
      <span v-if="editBusy">{{ t('Comparing…') }}</span>
    </div>
    <div v-if="draft&&address!==undefined" class="panel-toolbar asset-tools"><code>0x{{ hex(address,8) }}</code><input v-model="byteText" class="byte-input" maxlength="2" aria-label="HEX" :disabled="editBusy" @keydown.enter="updateByte"/><button class="btn primary" :disabled="editBusy||!matches||loading" @click="updateByte">{{ t('Apply edit') }}</button></div>
    <div v-if="editError||displayPages.error" class="error-banner" role="alert">{{ editError||displayPages.error }}</div><div v-if="exportNotice" class="notice">{{ exportNotice }}</div>
    <div v-if="error||scanError" class="error-banner" role="alert">{{ error||scanError }}</div>
    <div v-if="scanning" class="notice" role="status">{{ t('Comparing…') }} <span v-if="scanned">{{ scanned.toLocaleString(language) }} / {{ size.toLocaleString(language) }} B</span></div>
    <div v-if="result" class="binary-summary">
      <strong v-if="result.firstDifference===null" class="positive">{{ t('Contents are equal') }}</strong><span v-else>{{ t('Total byte differences') }}: <b>{{ (result.changed+result.leftOnly+result.rightOnly).toLocaleString(language) }}</b></span>
      <span class="warning">{{ t('Changed') }}: {{ result.changed.toLocaleString(language) }}</span><span class="negative">{{ t('Left only') }}: {{ result.leftOnly.toLocaleString(language) }}</span><span class="positive">{{ t('Right only') }}: {{ result.rightOnly.toLocaleString(language) }}</span>
      <button v-if="result.firstDifference!==null" class="btn" @click="go(result.firstDifference!)"><ArrowDownToLine :size="14"/>{{ t('First difference') }} · 0x{{ hex(result.firstDifference,8) }}</button><button v-if="result.lastDifference!==null" class="btn" @click="go(result.lastDifference!)">{{ t('Last difference') }} · 0x{{ hex(result.lastDifference,8) }}</button>
    </div>
    <div v-if="!left&&!right" class="asset-empty">{{ t('Open two files to compare.') }}</div><div v-else-if="loading" class="asset-empty">{{ t('Comparing…') }}</div><div v-else-if="!pageRows.length" class="asset-empty">{{ t('No bytes on this page.') }}</div>
    <div v-else class="hex-scroll selectable">
      <div class="hex-grid hex-heading"><span>{{ t('Offset') }}</span><span>{{ t('LEFT') }} · HEX</span><span>ASCII</span><span>{{ t('RIGHT') }} · HEX</span><span>ASCII</span></div>
      <div v-for="(row,index) in pageRows" :key="offset+index*16" class="hex-grid hex-row">
        <code class="hex-address">{{ hex(offset+index*16,8) }}</code>
        <div class="hex-bytes"><code v-for="i in row" :key="i" :class="[kind(i,'left'),{editable:draft?.side==='left'&&leftPage[i]!==undefined,chosen:draft?.side==='left'&&address===offset+i}]" @click="selectByte('left',i)">{{ leftPage[i]===undefined?'··':hex(leftPage[i]) }}</code></div><div class="hex-ascii"><code v-for="i in row" :key="i" :class="kind(i,'left')">{{ symbol(leftPage,i) }}</code></div>
        <div class="hex-bytes"><code v-for="i in row" :key="i" :class="[kind(i,'right'),{editable:draft?.side==='right'&&rightPage[i]!==undefined,chosen:draft?.side==='right'&&address===offset+i}]" @click="selectByte('right',i)">{{ rightPage[i]===undefined?'··':hex(rightPage[i]) }}</code></div><div class="hex-ascii"><code v-for="i in row" :key="i" :class="kind(i,'right')">{{ symbol(rightPage,i) }}</code></div>
      </div>
    </div>
    <footer class="asset-status"><span>{{ t('Current page') }}: 0x{{ hex(offset,8) }} – 0x{{ hex(Math.max(offset,Math.min(size,offset+pageSize)-1),8) }}</span><span v-if="paired&&!loading">{{ t('Byte differences on page') }}: {{ pageStats.changed+pageStats.leftOnly+pageStats.rightOnly }}</span><span>{{ size.toLocaleString(language) }} B</span></footer>
  </section>
</template>
<style scoped>
.offset-input{width:125px;font-family:var(--mono);font-size:12px}.binary-summary{display:flex;align-items:center;flex-wrap:wrap;gap:14px;padding:10px 12px;border-bottom:1px solid var(--border);background:var(--panel-alt);font-size:12px}.binary-summary .btn{font-size:11px}
.hex-scroll{flex:1;overflow:auto;background:var(--panel);min-height:0}.hex-grid{display:grid;grid-template-columns:minmax(84px,auto) repeat(2,1fr 16ch);gap:10px;align-items:center;width:max-content;min-width:100%;padding:0 12px;font:12px var(--mono)}
.hex-heading{position:sticky;top:0;z-index:1;height:36px;background:var(--panel-alt);color:var(--muted);border-bottom:1px solid var(--border)}
.hex-row{height:26px;border-bottom:1px solid color-mix(in srgb,var(--border) 48%,transparent)}.hex-row:nth-child(even){background:color-mix(in srgb,var(--panel-alt) 24%,var(--panel))}
.hex-address{color:var(--muted)}.hex-bytes{display:grid;grid-template-columns:repeat(16,2.4ch);gap:2px}.hex-ascii{display:grid;grid-template-columns:repeat(16,1ch)}.hex-row code{text-align:center;padding:2px 0;white-space:pre}.hex-row .changed{background:color-mix(in srgb,var(--amber) 26%,var(--panel));color:var(--amber)}.hex-row .added{background:color-mix(in srgb,var(--green) 25%,var(--panel));color:var(--green)}.hex-row .removed{background:color-mix(in srgb,var(--red) 25%,var(--panel));color:var(--red)}.hex-row .missing{color:var(--muted);opacity:.6}
.hex-bytes .editable{cursor:pointer}.hex-bytes .chosen{outline:1px solid var(--accent);outline-offset:-1px}.byte-input{width:56px;font:13px var(--mono);text-align:center}
</style>
