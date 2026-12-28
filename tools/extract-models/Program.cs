// usage: dotnet run -c Release -- [game folder] [output file]
using System.Text; using CUE4Parse.Compression; using CUE4Parse.FileProvider; using CUE4Parse.MappingsProvider.Usmap; using CUE4Parse.UE4.Versions; using CUE4Parse.UE4.Assets.Exports.StaticMesh; using CUE4Parse.UE4.Assets.Exports.Material; using CUE4Parse.UE4.Assets.Exports.Texture; using CUE4Parse.UE4.Objects.Core.Misc; using CUE4Parse.Encryption.Aes; using CUE4Parse_Conversion.Textures; using SkiaSharp;
var game = args.Length > 0 ? args[0] : @"D:\Steam\steamapps\common\Satisfactory"; var target = args.Length > 1 ? args[1] : "../../assets/models.bin";
if (!File.Exists(OodleHelper.OodleFileName)) OodleHelper.DownloadOodleDll();
OodleHelper.Initialize(OodleHelper.OodleFileName);
var p = new DefaultFileProvider(Path.Combine(game, "FactoryGame", "Content", "Paks"), SearchOption.TopDirectoryOnly, new VersionContainer(EGame.GAME_UE5_6), StringComparer.OrdinalIgnoreCase);
p.MappingsContainer = new FileUsmapTypeMappingsProvider(Usmap.Fix(Path.Combine(game, "CommunityResources", "FactoryGame.usmap")), StringComparer.OrdinalIgnoreCase);
p.Initialize(); p.SubmitKey(new FGuid(), new FAesKey(new byte[32])); p.Mount();
const string B = "FactoryGame/Content/FactoryGame/Buildable/Factory/";
var debug = Environment.GetEnvironmentVariable("DEBUG_DIR");
if (debug != null) foreach (var bp in new[] { "CA_Splitter/Build_ConveyorAttachmentSplitter", "CA_Merger/Build_ConveyorAttachmentMerger", "CA_SplitterSmart/Build_ConveyorAttachmentSplitterSmart", "ConveyorPoleStackable/Build_ConveyorPoleStackable", "ConveyorPole/Build_ConveyorPole", "ConveyorLiftMk1/Build_ConveyorLiftMk1", "ConveyorBeltMk1/Build_ConveyorBeltMk1", "ConveyorLiftMk6/Build_ConveyorLiftMk6" })
  foreach (var ex in p.LoadPackage(B + bp + ".uasset").GetExports()) { var s = string.Join("; ", ex.Properties.Where(q => q.Name.Text.StartsWith("Relative") || q.Name.Text.Contains("Mesh") || q.Name.Text.Contains("mFlip")).Select(q => q.Name.Text + "=" + q.Tag?.ToString())); if (s != "") Console.WriteLine($"{bp.Split('/')[1]} {ex.ExportType} {ex.Name}: {s}"); }
if (debug != null) foreach (var bp in new[] { "CA_Splitter/Build_ConveyorAttachmentSplitter", "CA_Merger/Build_ConveyorAttachmentMerger", "CA_SplitterSmart/Build_ConveyorAttachmentSplitterSmart", "ConveyorPoleStackable/Build_ConveyorPoleStackable", "ConveyorPole/Build_ConveyorPole", "ConveyorBeltMk6/Build_ConveyorBeltMk6" }) File.WriteAllText(Path.Combine(debug, bp.Split('/')[1] + ".json"), Newtonsoft.Json.JsonConvert.SerializeObject(p.LoadPackage(B + bp + ".uasset").GetExports(), Newtonsoft.Json.Formatting.Indented));
if (debug != null && args.Contains("only")) return;
var list = new List<(string name, string path)> { ("split", "CA_Splitter/Mesh/SM_Splitter_01"), ("merge", "CA_Merger/Mesh/SM_Merger_01"), ("smart", "CA_SplitterSmart/Mesh/SM_SplitterSmart_01"), ("pole", "ConveyorPoleStackable/Mesh/ConveyorPoleMulti_01_static"), ("pole_short", "ConveyorPole/Mesh/SM_ConveyorPole_01"), ("item", "/FactoryGame/Content/FactoryGame/Resource/Parts/IronIngot/SM_IronIngot_01"), ("lift_bottom", "ConveyorLiftMk1/Mesh/SM_ConveyorLift_Bottom_01"), ("lift_top", "ConveyorLiftMk1/Mesh/SM_ConveyorLift_Top_01") };
for (int k = 1; k <= 6; k++) { list.Add(($"belt{k}", $"ConveyorBeltMk{k}/Mesh/SM_ConveyorBelt_Mk{k}")); list.Add(($"lift_mid{k}", k == 1 ? "ConveyorLiftMk1/Mesh/SM_ConveyorLiftMid_MK1_01" : $"ConveyorLiftMk{k}/Mesh/ConveyorLiftMid_Mk{k}_static_LOD0")); }
var textures = new List<(string name, byte[] png)>(); var body = new MemoryStream(); var w = new BinaryWriter(body);
void Str(BinaryWriter o, string s) { var b = Encoding.UTF8.GetBytes(s); o.Write(b.Length); o.Write(b); }
int Tex(UTexture t, int max) {
  int at = textures.FindIndex(x => x.name == t.Name); if (at >= 0) return at;
  var c = TextureDecoder.Decode(t, new CUE4Parse_Conversion.Options.ExportOptions()); using var bmp = c.ToSkBitmap(); int s = Math.Min(max, bmp.Width);
  using var small = bmp.Resize(new SKImageInfo(s, s, SKColorType.Rgba8888, SKAlphaType.Unpremul), SKFilterQuality.High); using var img = SKImage.FromBitmap(small); using SKData data = img.Encode(SKEncodedImageFormat.Png, 100);
  textures.Add((t.Name, data.ToArray())); if (debug != null) File.WriteAllBytes(Path.Combine(debug, t.Name + ".png"), data.ToArray()); return textures.Count - 1;
}
w.Write(list.Count);
foreach (var (name, path) in list) {
  var sm = p.LoadPackageObject<UStaticMesh>((path[0] == '/' ? path[1..] : B + path) + "." + path.Split('/').Last()); var lods = sm.RenderData.LODs.Where(l => l.PositionVertexBuffer?.Verts?.Length > 0).Take(2).ToArray();
  Str(w, name); w.Write(lods.Length); var vs = lods[0].PositionVertexBuffer.Verts;
  Console.WriteLine($"{name}: {string.Join("/", lods.Select(l => l.IndexBuffer.Length / 3))} tris, x {vs.Min(v => v.X):F0}..{vs.Max(v => v.X):F0} y {vs.Min(v => v.Y):F0}..{vs.Max(v => v.Y):F0} z {vs.Min(v => v.Z):F0}..{vs.Max(v => v.Z):F0}");
  foreach (var l in lods) {
    var pv = l.PositionVertexBuffer.Verts; w.Write(pv.Length);
    for (int i = 0; i < pv.Length; i++) { var q = l.VertexBuffer.UV[i]; var n = (CUE4Parse.UE4.Objects.Core.Math.FVector)q.Normal[2]; w.Write((float)pv[i].X); w.Write((float)pv[i].Y); w.Write((float)pv[i].Z); w.Write((float)n.X); w.Write((float)n.Y); w.Write((float)n.Z); w.Write(q.UV[0].U); w.Write(q.UV[0].V); }
    w.Write(l.Sections.Length);
    foreach (var s in l.Sections) {
      var mat = sm.StaticMaterials[s.MaterialIndex].MaterialInterface?.Load<UMaterialInterface>(); var q = new CMaterialParams2(); mat?.GetParams(q, Enum.GetValues<EMaterialDepth>().Last());
      int T(params string[] keys) { foreach (var k in keys) if (q.Textures.TryGetValue(k, out var v) && v.Load() is UTexture t) return Tex(t, 512); return -1; }
      w.Write(T("Albedo", "BaseColour", "PM_Diffuse")); w.Write(T("ReflectionMap", "Relf")); w.Write(T("AOMasks"));
      Console.WriteLine($"   {mat?.Name} {s.NumTriangles}"); w.Write(s.NumTriangles * 3); for (int i = 0; i < s.NumTriangles * 3; i++) w.Write((uint)l.IndexBuffer[s.FirstIndex + i]);
    }
  }
}
Directory.CreateDirectory(Path.GetDirectoryName(Path.GetFullPath(target))); using (var f = new BinaryWriter(File.Create(target))) { f.Write(Encoding.ASCII.GetBytes("SBM1")); f.Write(textures.Count); foreach (var (n, b) in textures) { Str(f, n); f.Write(b.Length); f.Write(b); } f.Write(body.ToArray()); }
Console.WriteLine($"{target}: {new FileInfo(target).Length / 1024} KB, {textures.Count} textures");
