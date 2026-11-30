<script setup lang="ts">
import {computed,ref,shallowRef,watch,onBeforeUnmount} from 'vue'
import {invoke} from '@tauri-apps/api/core'
import {ScanLine,Square,ChevronLeft,ChevronRight,Download} from 'lucide-vue-next'
import type {Language,LargeTextResponse,LargeTextSummary,LargeTextPage,LargeLinePair,LargeLine} from '../contracts'
import type {AssetReader} from '../lib/asset-io'
import {isDesktop,cancelJob,chooseSavePath,activeSyncJobs} from '../lib/bridge'
import {translate} from '../lib/i18n'
const props=defineProps<{left?:AssetReader;right?:AssetReader;language:Language}>()
const t=(key:string,...args:(string|number)[])=>translate(props.language,key,...args)
const resultId=ref(''),summary=shallowRef<LargeTextSummary>(),data=shallowRef<LargeTextPage>({total:0,rows:[]})
const busy=ref(false),pageBusy=ref(false),exporting=ref(false),error=ref(''),notice=ref('')
const page=ref(0),filter=ref('changed'),jumpNumber=ref('1'),selected=shallowRef<LargeLinePair>()
const PAGE=100
const pages=computed(()=>Math.max(1,Math.ceil(data.value.total/PAGE)))
const ready=computed(()=>isDesktop&&!!props.left?.ref.path&&!!props.right?.ref.path)
let epoch=0,pageEpoch=0,jobId='',alive=true
const exportJob=ref('')
function clear(){
  epoch++;pageEpoch++
  if(jobId)void cancelJob(jobId).catch(()=>{})
  if(resultId.value)void invoke('discard_large_text_result',{resultId:resultId.value}).catch(()=>{})
  resultId.value='';summary.value=undefined;data.value={total:0,rows:[]};selected.value=undefined
  jobId='';busy.value=false;pageBusy.value=false
}
watch([()=>props.left,()=>props.right],()=>{clear();error.value='';notice.value=''})
async function compare(){
  if(!ready.value||busy.value||exporting.value)return
  clear();const id=++epoch;jobId=crypto.randomUUID();busy.value=true;error.value='';notice.value=''
  try{
    const next=await invoke<LargeTextResponse>('compare_large_text',{left:props.left!.ref,right:props.right!.ref,jobId})
    if(!alive||id!==epoch){void invoke('discard_large_text_result',{resultId:next.resultId}).catch(()=>{});return}
    summary.value=next.summary;filter.value='changed';page.value=0;resultId.value=next.resultId
  }catch(e){if(alive&&id===epoch)error.value=String(e)}
  finally{if(id===epoch){jobId='';busy.value=false}}
}
async function loadPage(){
  const id=resultId.value,request=++pageEpoch
  if(!id)return
  pageBusy.value=true;selected.value=undefined
  try{const next=await invoke<LargeTextPage>('large_text_page',{resultId:id,offset:page.value*PAGE,limit:PAGE,filter:filter.value});if(alive&&request===pageEpoch&&resultId.value===id)data.value=next}
  catch(e){if(alive&&request===pageEpoch)error.value=String(e)}
  finally{if(request===pageEpoch)pageBusy.value=false}
}
watch(filter,()=>{page.value=0},{flush:'sync'})
watch([resultId,filter,page],()=>void loadPage(),{flush:'post'})
function jump(){
  const n=Number(jumpNumber.value),max=Math.max(summary.value?.leftLines||0,summary.value?.rightLines||0)
  if(!/^\d+$/.test(jumpNumber.value)||!Number.isSafeInteger(n)||n<1||n>max){error.value=t('Invalid line number');return}
  error.value='';filter.value='all';page.value=Math.floor((n-1)/PAGE)
}
async function exportReport(){
  const id=resultId.value;if(!id||exporting.value)return
  exporting.value=true;activeSyncJobs.value++;error.value='';notice.value=''
  try{
    const path=await chooseSavePath('large-text-differences.json')
    if(!path||!alive||id!==resultId.value)return
    exportJob.value=crypto.randomUUID()
    await invoke('export_large_text',{resultId:id,path,jobId:exportJob.value})
    if(alive&&id===resultId.value)notice.value=t('Report exported.')
  }catch(e){if(alive)error.value=String(e)}
  finally{exportJob.value='';exporting.value=false;activeSyncJobs.value--}
}
const status=(s:string)=>t(({same:'Identical',different:'Changed',leftOnly:'Left only',rightOnly:'Right only'})[s]||s)
function lineText(line:LargeLine|null){return line?line.preview+(line.truncated?' …':''):'—'}
onBeforeUnmount(()=>{alive=false;clear();if(exportJob.value)void cancelJob(exportJob.value).catch(()=>{})})
</script>
<template>
  <section class="asset-module large-text-workspace">
    <div class="panel-toolbar asset-tools">
      <button class="btn primary" :disabled="!ready||busy||exporting" @click="compare"><ScanLine :size="15"/>{{ t('Index and compare') }}</button><button v-if="busy" class="btn danger" @click="clear"><Square :size="14"/>{{ t('Cancel') }}</button>
      <template v-if="summary"><label>{{ t('Filter status') }} <select v-model="filter"><option value="changed">{{ t('All differences') }}</option><option value="all">{{ t('All files') }}</option><option v-for="s in ['different','leftOnly','rightOnly','same']" :key="s" :value="s">{{ status(s) }}</option></select></label>
      <label>{{ t('Line number') }} <input v-model="jumpNumber" class="line-number" inputmode="numeric" @keydown.enter="jump"/></label><button class="btn" @click="jump">{{ t('Go to') }}</button>
      <span class="spacer"/><button class="btn" :disabled="exporting" @click="exportReport"><Download :size="15"/>JSON</button><button v-if="exporting&&exportJob" class="btn danger" @click="cancelJob(exportJob).catch(()=>{})">{{ t('Cancel') }}</button></template>
    </div>
    <div class="notice">{{ t('Large text mode compares UTF-8 lines at the same position, including line endings. It uses disk indexes, not edit-distance alignment.') }}</div>
    <div v-if="!isDesktop" class="notice">{{ t('Large text indexing requires the desktop app.') }}</div>
    <div v-if="error" role="alert" class="error-banner">{{ error }}</div><div v-if="notice" class="notice">{{ notice }}</div>
    <div v-if="busy" class="asset-empty">{{ t('Building disk index…') }}</div>
    <template v-else-if="summary">
      <div class="line-summary"><span>{{ t('LEFT') }}: {{ summary.leftLines.toLocaleString(language) }} {{ t('Lines') }}</span><span>{{ t('RIGHT') }}: {{ summary.rightLines.toLocaleString(language) }} {{ t('Lines') }}</span><span>{{ t('Identical') }}: {{ summary.equalLines.toLocaleString(language) }}</span><span class="warning">{{ t('Changed') }}: {{ summary.changed.toLocaleString(language) }}</span><span class="negative">{{ t('Left only') }}: {{ summary.leftOnly.toLocaleString(language) }}</span><span class="positive">{{ t('Right only') }}: {{ summary.rightOnly.toLocaleString(language) }}</span></div>
      <div class="line-scroll selectable">
        <div class="line-grid line-heading"><span>{{ t('Line number') }}</span><span>{{ t('LEFT') }}</span><span>{{ t('RIGHT') }}</span><span>{{ t('STATUS') }}</span></div>
        <div v-if="pageBusy" class="asset-empty">{{ t('Comparing…') }}</div>
        <div v-for="row in (pageBusy?[]:data.rows)" :key="row.line" class="line-grid line-item" :class="['line-'+row.status,{selected:selected?.line===row.line}]" tabindex="0" @click="selected=row" @keydown.enter="selected=row">
          <code>{{ row.line }}</code>
          <pre :title="lineText(row.left)">{{ lineText(row.left) }}</pre><pre :title="lineText(row.right)">{{ lineText(row.right) }}</pre>
          <span>{{ status(row.status) }}</span>
        </div>
        <div v-if="!data.rows.length&&!pageBusy" class="asset-empty">{{ t('No changes match this filter.') }}</div>
      </div>
      <div v-if="selected" class="line-detail selectable"><div v-for="side in (['left','right'] as const)" :key="side"><strong>{{ t(side==='left'?'LEFT':'RIGHT') }} · {{ selected.line }}</strong><template v-if="selected[side]"><small>{{ t('Offset') }} {{ selected[side]!.offset }} · {{ selected[side]!.bytes }} B · {{ selected[side]!.ending.toUpperCase() }}</small><pre>{{ lineText(selected[side]) }}</pre><small v-if="selected[side]!.truncated">{{ t('Preview truncated; the full line was compared.') }}</small></template><span v-else>—</span></div></div>
      <footer class="asset-status"><span>{{ data.total.toLocaleString(language) }} {{ t('Lines') }}</span><button class="btn-icon" :disabled="page===0||pageBusy" @click="page--"><ChevronLeft :size="16"/></button><span>{{ page+1 }} / {{ pages }}</span><button class="btn-icon" :disabled="page+1>=pages||pageBusy" @click="page++"><ChevronRight :size="16"/></button></footer>
    </template>
    <div v-else class="asset-empty"><ScanLine :size="32"/>{{ t('Open two files to compare.') }}</div>
  </section>
</template>
<style scoped>
.spacer{flex:1}.line-number{width:95px}.line-summary{display:flex;gap:13px;flex-wrap:wrap;padding:10px 12px;border-bottom:1px solid var(--border);background:var(--panel-alt);font-size:11px}.line-scroll{flex:1;min-height:0;overflow:auto}.line-grid{display:grid;grid-template-columns:90px minmax(180px,1fr) minmax(180px,1fr) 115px;gap:12px;align-items:center;min-width:620px;padding:8px 12px;border-bottom:1px solid var(--border);font-size:12px}.line-heading{position:sticky;top:0;background:var(--panel-alt);color:var(--muted);font-weight:600;z-index:1}.line-item pre{margin:0;overflow:hidden;white-space:pre;text-overflow:ellipsis;font:12px var(--mono)}.line-different{background:color-mix(in srgb,var(--amber) 11%,var(--panel))}.line-leftOnly{background:color-mix(in srgb,var(--red) 10%,var(--panel))}.line-rightOnly{background:color-mix(in srgb,var(--green) 10%,var(--panel))}.line-item.selected{outline:1px solid var(--accent);outline-offset:-1px}.line-detail{display:grid;grid-template-columns:1fr 1fr;max-height:35%;overflow:auto;padding:10px;gap:12px;border-top:1px solid var(--border);background:var(--panel-alt)}.line-detail>div{min-width:0;display:flex;flex-direction:column;gap:5px}.line-detail pre{white-space:pre-wrap;overflow-wrap:anywhere;font:12px var(--mono);margin:0}.line-detail small{font-size:11px;color:var(--muted)}
</style>
