# Rasterize a Cornell Box in Eidos

The [renderer](main.eidos) uses 32 triangles to model an open room, two boxes and a rectangular ceiling light. It follows the classic Cornell Box layout with its own dimensions and materials. All rendering runs on the CPU using only the Eidos standard library.

Run the following commands from this directory with `eidosc` on your path.

```powershell
eidosc build main.eidos -o cornell.exe
.\cornell.exe scene.ppm
.\cornell.exe wire.ppm full wire
.\cornell.exe depth.ppm full depth
```

The default output is an 800 × 800 binary PPM image. Pass `preview` as the second argument for a 160 × 160 image. Use a new filename for each render. The program preserves existing files.

## Projection and visibility

The camera sits at `(0, 278, -800)` and looks along positive Z. All vertices in this fixed scene lie in front of the camera, so the renderer can divide by depth directly. It does not clip triangles that cross the near plane.

`cover` evaluates oriented edge functions at four samples per pixel and interpolates reciprocal depth using barycentric coordinates. Each sample keeps only the closest triangle. The wireframe pass uses the same depth test to hide occluded edges.

## Lighting

The renderer samples 64 points on the light and tests occlusion in each box's local coordinate system. A surface point that sees only part of the light receives a partial shadow. The renderer approximates indirect color from the walls and darkening near corners. It does not solve for global illumination.
