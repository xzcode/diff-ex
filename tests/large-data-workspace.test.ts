import {describe,it,expect} from 'vitest'
import {newSession,decodeWorkspace,defaultPreferences} from '../src/lib/workspace'
describe('large text workspace',()=>{
  it('restores only file descriptors, never ephemeral index results',()=>{
    const s=newSession('largeText')
    s.assetSources!.left={path:'/tmp/large.log',name:'large.log',size:2_000_000_000,modified:'123'}
    const w={version:1,sessions:[s],activeId:s.id,preferences:defaultPreferences,savedSessions:[]}
    const next=decodeWorkspace(JSON.stringify(w))
    expect(next.sessions[0]?.kind).toBe('largeText')
    expect(next.sessions[0]?.assetSources?.left?.size).toBe(2_000_000_000)
    expect(next.sessions[0]?.left.content).toBe('')
  })
})
