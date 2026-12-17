// Each button press gets a fresh instance. These small, fixed programs only
// allocate during one call to main; the instance owns the whole arena.
async function runEidosExample(encoded) {
  const bytes = Uint8Array.from(atob(encoded), (c) => c.charCodeAt(0))
  const stdout = []
  let heap, instance
  const env = {
    malloc(size) {
      const address = heap
      heap += Math.ceil(Number(size) / 16) * 16
      const memory = instance.exports.memory
      const extra = heap - memory.buffer.byteLength
      if (extra > 0) memory.grow(Math.ceil(extra / 65536))
      return address
    },
    free() {},
    putchar(c) {
      stdout.push(c)
      return c
    },
  }
  const wasm = await WebAssembly.instantiate(bytes, { env })
  instance = wasm.instance
  heap = instance.exports.__heap_base.value
  if (instance.exports.main() !== 0) throw Error('Example exited unsuccessfully')
  return new TextDecoder().decode(Uint8Array.from(stdout)).trimEnd()
}
if (typeof module !== 'undefined') module.exports = runEidosExample
