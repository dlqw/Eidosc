// Palette slots are sky, wisps, sun, water, distant slopes and foreground pines.
// Each line corresponds to one hour from 14:00 to 20:00.
const colors = [
  '368dc1 469fcb 5db0d2 7cc2d9 9ed5df bde6e9 d5efe9 eef8e9 fff4d4 fffde6 7ec2cf 509bba 407b9c 83a9c4 5785a9 45678a 25476a 102944',
  '4283bc 539ac6 73afd1 94c5d9 bcd9db dfebdd f1edcc ffedc7 fff1d3 fffce5 83bccd 649ab9 5c719e 9fa8c2 747fa6 5d5785 39406b 151e42',
  '595ca5 776eb3 9c80b6 c793b1 e9adad fbc4a2 ffdda8 ffe8ac ffe0aa ffffda f6b898 d88591 956488 c0779a a6598a 76487c 413464 201e40',
  '503785 734596 a9529b d85a94 f67a80 ff986b ffb966 ffd17d ffaf78 fff5bf ff976f e66175 ac4975 d85971 a73c67 7a3063 45255b 130f32',
  '29245d 3d2e76 634094 9b4c9b cd5287 f0666e ff925d ffa864 ff9378 ffe5a0 f18270 b64b76 623875 b24b79 843771 562869 331e56 0e102c',
  '14143d 252055 322868 49367d 634387 965592 e16b88 f69681 c25d95 ffca91 975184 613476 412a64 693979 4f306d 312059 221c45 0e0e26',
  '0d1036 131842 182052 242a65 303675 47468e 5a559c 8263a4 5557a0 fff3ca 645993 484580 303266 3e3873 302e64 232555 18183d 090c22',
].map((line) => line.split(' '))

// Coalesce horizontal runs so that no pixels need to be painted by client JS.
function landscape(text, index) {
  const paths = colors[index].map(() => '')
  const rows = text.split('\n')
  for (const [y, row] of rows.entries()) {
    for (const run of row.matchAll(/(.)\1*/g)) {
      paths[parseInt(run[1], 18)] += `M${run.index} ${y}h${run[0].length}`
    }
  }
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${rows[0].length} ${rows.length}" shape-rendering="crispEdges"><g transform="translate(0 .5)">${paths.map((d, i) => `<path stroke="#${colors[index][i]}" d="${d}"/>`).join('')}</g></svg>`
}

function circle(text) {
  const ends = text.split(' ').map(Number)
  const points = ends.map((_, i) => {
    const angle = (i * 2 * Math.PI) / ends.length
    return `${(200 + 194 * Math.sin(angle)).toFixed(2)} ${(200 - 194 * Math.cos(angle)).toFixed(2)}`
  })
  const lines = ends.map((end, start) => `M${points[start]}L${points[end]}`).join('')
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 400">
   <defs><linearGradient id="s" x2="0.85" y2="1">
     <stop stop-color="#76ead4"/><stop offset=".4" stop-color="#40c4e9"/>
     <stop offset=".68" stop-color="#9387eb"/><stop offset="1" stop-color="#ffc49a"/>
   </linearGradient></defs>
   <path d="${lines}" stroke-width=".7" fill="none" stroke="url(#s)"/>
  </svg>`
}

export function drawFrames(read, write) {
  const frames = read('website/data/valley.txt').trim().split('\n\n')
  frames.forEach((rows, i) => write(`demos/valley-${14 + i}.svg`, landscape(rows, i)))
  const curves = read('website/data/chords.txt').trim().split('\n')
  curves.forEach((curve, i) => write(`demos/chords-${2 + i}.svg`, circle(curve)))
}
