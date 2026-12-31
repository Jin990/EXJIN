import assert from 'node:assert/strict'
import test from 'node:test'
const { buildRealFpsProfile } = await import('../src/exjin/real-fps-profile.ts')
const { buildAdvisorRecommendation, capDensity } = await import('../src/exjin/hardware-advisor.ts')

const choices = {
  upscaler: ['dlss', 'fsr', 'off'],
  upscaler_mode: ['quality','balanced','performance','ultra performance'],
  frame_generation: ['off','2x'],
  draw_scale: ['60%', '80%', '100%'],
  crowd_density: ['10%', '25%', '100%'],
  traffic_density: ['10%', '25%', '100%'],
}
const definitions = new Map(Object.entries(choices).map(([key, values]) => [key, {key, choices: values, advanced: false, launchOnly: false}]))
const base = {output: '1920x1080', tier: '936p', definitions, resolutions:['1920x1080','1664x936','1280x720'],
  supportsDlss: true, supportsFsr: true,
  values:{upscaler:'dlss',upscaler_mode:'quality',frame_generation:'2x',draw_scale:'80%',crowd_density:'10%',traffic_density:'10%'}}

test('real-FPS profile reduces actual requested output pixel workload and turns FG off', () => {
  const p = buildRealFpsProfile(base)
  assert.equal(p.launch.resolution, '1664x936')
  assert.ok(Math.abs(p.outputPixelReductionPct - 24.8888888889) < 0.001)
  assert.deepEqual(p.settings, {upscaler_mode:'performance',frame_generation:'off'})
  assert.equal(p.available, true)
  const max = buildRealFpsProfile({...base,tier:'720p'})
  assert.equal(max.launch.resolution,'1280x720')
  assert.ok(Math.abs(max.outputPixelReductionPct - 55.5555555556) < 0.001)
  assert.equal(max.settings.draw_scale,'60%')
  assert.equal(max.settings.crowd_density,undefined)
  assert.equal(max.settings.traffic_density,undefined)
})

test('does not upscale existing lower output, distort aspect ratio or change better explicit settings', () => {
  const p = buildRealFpsProfile({...base,output:'1280x720',values:{...base.values,upscaler_mode:'ultra performance',frame_generation:'off'}})
  assert.deepEqual(p.launch,{})
  assert.deepEqual(p.settings,{})
  assert.equal(p.available,false)
  for (const next of [{...base,output:'1920x1200'}, {...base,resolutions:['1920x1080']}]) {
    assert.deepEqual(buildRealFpsProfile(next).launch,{})
  }
})

test('pinned FG blocks real-FPS profile and unsupported or conflicting settings are not applied', () => {
  const pinned = buildRealFpsProfile({...base,pins:{frame_generation:'2x'}})
  assert.equal(pinned.available,false)
  assert.match(pinned.blockedReason,/pinned on/)
  const max = buildRealFpsProfile({...base,tier:'720p',values:{...base.values,lod_scale:'0.5',traffic_density:'25%',crowd_density:'5%'}})
  assert.equal(max.settings.draw_scale,undefined)
  assert.equal(max.settings.crowd_density,undefined)
  assert.equal(max.settings.traffic_density,'10%')
  const unknown = buildRealFpsProfile({...base,supportsDlss:false,supportsFsr:false,values:{upscaler:'default',upscaler_mode:'default'}})
  assert.deepEqual(unknown.settings,{})
  const incompatible = buildRealFpsProfile({...base,supportsDlss:false,values:{upscaler:'dlss',upscaler_mode:'quality'}})
  assert.deepEqual(incompatible.settings,{})
})

test('6GB advisor must not increase already low population density', () => {
  assert.equal(capDensity('5%','10%'),'5%')
  assert.equal(capDensity('40%','10%'),'10%')
  const rec = buildAdvisorRecommendation(
    {gpu:'NVIDIA GeForce RTX 3050 6GB Laptop GPU',arch:'ampere',vramBytes:6*2**30,logicalCores:12},
    {crowd_density:'5%',traffic_density:'10%'},{console:'series-s',resolution:'1920x1080'})
  assert.equal(rec.proposedSettings.crowd_density,'5%')
  assert.equal(rec.proposedSettings.traffic_density,'10%')
})
