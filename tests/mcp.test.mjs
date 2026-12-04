import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { createInterface } from 'node:readline'
import { mkdtemp, rm, readFile, mkdir, access } from 'node:fs/promises'
import { join } from 'node:path'
import { tmpdir } from 'node:os'
import { fileURLToPath } from 'node:url'

// A real stdio client, real container on disk. No fake Provider or web session.
test('Tern MCP creates and inspects only within the operator root; final review and host capabilities stay unavailable', { timeout: 12000 }, async t => {
  const tmp=await mkdtemp(join(tmpdir(),'tern-mcp-')), workspace=join(tmp,'办公 文档'), data=join(tmp,'data')
  await mkdir(workspace); await mkdir(data)
  const child=spawn(process.execPath,[fileURLToPath(new URL('../runtime/mcp.mjs',import.meta.url)), workspace, data],{stdio:['pipe','pipe','inherit'],windowsHide:true,env:{...process.env,TERN_OFFICE_TRUSTED_CODE:'0'}})
  const exit=once(child,'exit'), pending=new Map();let seq=0
  const line=createInterface({input:child.stdout});line.on('line',s=>{const r=JSON.parse(s);pending.get(r.id)?.(r);pending.delete(r.id)})
  const send=(method,params={})=>new Promise(resolve=>{const id=++seq;pending.set(id,resolve);child.stdin.write(JSON.stringify({jsonrpc:'2.0',id,method,params})+'\n')})
  const call=async(name,args)=>(await send('tools/call',{name,arguments:args})).result
  t.after(async()=>{child.stdin.end();await exit;await rm(tmp,{recursive:true,force:true})})
  assert.equal((await send('initialize',{protocolVersion:'2025-06-18'})).result.protocolVersion,'2025-06-18')
  assert.equal((await send('tools/list')).result.tools.some(x=>x.name==='univer_execute'),false)
  const uri='tern-office://skills/univer-board/references/sequence.md'
  assert.ok((await send('resources/list')).result.resources.some(r=>r.uri===uri));assert.match((await send('resources/read',{uri})).result.contents[0].text,/sequence/i)
  assert.ok((await send('resources/read',{uri:'tern-office://skills/../../NOTICE'})).error)
  const file=join(workspace,'资料.univer');const created=await call('univer_new',{file});assert.equal(created.isError,false,created.content[0]?.text)
  assert.equal((await readFile(file)).subarray(0,16).toString(),'SQLite format 3\0')
  const status=await call('univer_status',{file});assert.equal(status.isError,false,status.content[0]?.text)
  assert.equal((await call('univer_new',{file})).isError,true)
  const outside=join(tmp,'outside.univer');assert.equal((await call('univer_new',{file:outside})).isError,true);await assert.rejects(access(outside))
  for(const action of ['merge','discard']) assert.equal((await call('univer_worktree',{file,worktreeId:'wt',action})).isError,true)
  assert.equal((await call('univer_new',{file:outside,workspace:tmp})).isError,true)
})
