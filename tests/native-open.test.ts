import {describe,it,expect} from 'vitest'
import {groupOpenTargets} from '../src/lib/native-open'
import {decodeBatchManifest} from '../src/lib/batch-manifest'
import {compareRaster,compareRasterAsync,type Raster} from '../src/lib/image-diff'
describe('OS open requests and manifest safety',()=>{
  it('pairs only compatible adjacent paths and keeps manifests separate',()=>{
    const t=(kind:'text'|'structured'|'binary'|'batch',path:string,format:'json'|'yaml'|null=null)=>({kind,path,format})
    const result=groupOpenTargets([t('text','a'),t('text','b'),t('structured','x','json'),t('structured','y','yaml'),t('batch','jobs.diffexbatch'),t('binary','c'),t('binary','d')])
    expect(result.map(g=>g.map(v=>v.path))).toEqual([['a','b'],['x'],['y'],['jobs.diffexbatch'],['c','d']])
  })
  it('preserves supported manifest options, rejects duplicate IDs and invalid tasks',()=>{
    const task={id:'one',kind:'git',left:'a',right:'b',leftRevision:'HEAD',rightRevision:'refs/heads/test',format:null,directoryOptions:{showHidden:false}}
    const [imported]=decodeBatchManifest(JSON.stringify({version:1,tasks:[task]}))
    expect(imported?.rightRevision).toBe('refs/heads/test')
    expect(imported?.directoryOptions).toEqual({showHidden:false})
    expect(imported?.format).toBeUndefined()
    expect(()=>decodeBatchManifest(JSON.stringify({version:1,tasks:[task,task]}))).toThrow()
    expect(()=>decodeBatchManifest(JSON.stringify({version:1,tasks:[{...task,kind:'shell'}]}))).toThrow()
  })
})
describe('cooperative pixel comparison',()=>{
  it('matches the synchronous exact result and refuses stale work',async()=>{
    const a:Raster={width:2,height:1,data:new Uint8ClampedArray([0,0,0,255,255,0,0,255])}
    const b:Raster={width:1,height:2,data:new Uint8ClampedArray([3,0,0,255,0,0,0,255])}
    expect(await compareRasterAsync(a,b,2)).toEqual(compareRaster(a,b,2))
    await expect(compareRasterAsync(a,b,0,()=>false)).rejects.toThrow('cancelled')
  })
})
