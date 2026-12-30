// Each button press gets a fresh instance. These small, fixed programs only
// allocate during one call to main; the instance owns the whole arena.
async function runEidosExample(encoded) {
  const bytes = Uint8Array.from(atob(encoded), (c) => c.charCodeAt(0))
  const stdout = []
  let heap, instance
  const sizes = new Map()
  const env = {
    malloc(size) {
      const address = heap
      heap += Math.ceil(Number(size) / 16) * 16
      const memory = instance.exports.memory
      const extra = heap - memory.buffer.byteLength
      if (extra > 0) memory.grow(Math.ceil(extra / 65536))
      sizes.set(address, Number(size))
      return address
    },
    free() {},
    // wasm32 lowers a wide multiply to a pair of little-endian words.
    __multi3(out, al, ah, bl, bh) {
      const wide = (lo, hi) => (hi << 64n) | BigInt.asUintN(64, lo)
      const product = wide(al, ah) * wide(bl, bh)
      const memory = new DataView(instance.exports.memory.buffer)
      memory.setBigUint64(out, product, true)
      memory.setBigUint64(out + 8, product >> 64n, true)
    },
    eidos_host_alloc(size) {
      return env.malloc(size)
    },
    eidos_host_free(ptr) {
      sizes.delete(ptr)
    },
    eidos_host_realloc(ptr, size) {
      const next = env.malloc(size)
      const bytes = new Uint8Array(instance.exports.memory.buffer)
      bytes.copyWithin(next, ptr, ptr + Math.min(sizes.get(ptr) || 0, Number(size)))
      sizes.delete(ptr)
      return next
    },
    eidos_host_abort() {
      throw Error('Example aborted')
    },
    eidos_rt_stdio(fd) {
      return fd
    },
    eidos_rt_write(fd, ptr, length) {
      if (fd !== 1) return 1
      for (const byte of new Uint8Array(instance.exports.memory.buffer, ptr, Number(length))) stdout.push(byte)
      return 0
    },
    eidos_host_putchar(c) {
      return env.putchar(c)
    },
    putchar(c) {
      stdout.push(c)
      return c
    },
  }
  const wasm = await WebAssembly.instantiate(bytes, { env })
  instance = wasm.instance
  heap = instance.exports.__heap_base.value
  const entry = instance.exports.eidos_main || instance.exports.main
  if (entry(0, 0) !== 0) throw Error('Example exited unsuccessfully')
  return new TextDecoder().decode(Uint8Array.from(stdout)).trimEnd()
}
if (typeof module !== 'undefined') module.exports = runEidosExample
