static class Usmap {
  public static string Fix(string path) {
    var b = File.ReadAllBytes(path); int o = 3; var U32 = (int at) => BitConverter.ToUInt32(b, at);
    if (b[2] != 1) return path;
    var hv = U32(o); o += 4; if (hv != 0) { o += 8; o += 4 + 20 * (int)U32(o); o += 4; }
    int sizes = o + 1; if (b[o] != 0) return path; o += 9; int body = o; var outp = new List<byte>(b.Length + 4096); int copied = body;
    int n = (int)U32(o); o += 4; for (int i = 0; i < n; i++) o += 1 + b[o];
    n = (int)U32(o); o += 4; for (int i = 0; i < n; i++) { int k = b[o + 4]; o += 5 + 4 * k; }
    void Type() { var t = b[o++]; switch (t) { case 26: Type(); o += 4; break; case 9: o += 4; break; case 8: case 25: Type(); break; case 24: Type(); Type(); break;
      case 28: outp.AddRange(b[copied..o]); outp.Add(0xFF); copied = o; break; } }
    n = (int)U32(o); o += 4; for (int i = 0; i < n; i++) { int c = BitConverter.ToUInt16(b, o + 10); o += 12; for (int j = 0; j < c; j++) { o += 7; Type(); } }
    outp.AddRange(b[copied..]); var len = BitConverter.GetBytes((uint)outp.Count);
    var tmp = Path.Combine(Path.GetTempPath(), "satisfactory-fixed.usmap");
    var head = b[..body]; len.CopyTo(head, sizes); len.CopyTo(head, sizes + 4); File.WriteAllBytes(tmp, [.. head, .. outp]); return tmp;
  }
}
