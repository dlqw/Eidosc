using Eidosup.Diagnostics;
using Eidosup.Distribution;
using Eidosup.Installation;

namespace Eidosc.Tests.Unit.Eidosup;

public sealed class ReleaseAssetLocatorTests
{
    [Fact]
    public void GetEidoscBundleAssetName_UsesNormalizedVersionAndRid()
    {
        var locator = new ReleaseAssetLocator();
        var platform = new PlatformContext("win-x64", "eidosc.exe", true, false, false);

        var assetName = locator.GetEidoscBundleAssetName("eidosc-v0.3.3-alpha.1", platform);

        Assert.Equal("eidosc-v0.3.3-alpha.1-win-x64.zip", assetName);
    }

    [Fact]
    public void ResolveEidoscBundleAsset_ReturnsMatchingAsset()
    {
        var locator = new ReleaseAssetLocator();
        var release = new EidosReleaseInfo(
            "eidosc-v0.3.3-alpha.1",
            "0.3.3-alpha.1",
            false,
            true,
            DateTimeOffset.UtcNow,
            [
                new EidosReleaseAsset("eidosc-v0.3.3-alpha.1-linux-x64.zip", "https://example.invalid/linux.zip"),
                new EidosReleaseAsset("eidosc-v0.3.3-alpha.1-win-x64.zip", "https://example.invalid/win.zip")
            ]);
        var platform = new PlatformContext("win-x64", "eidosc.exe", true, false, false);

        var asset = locator.ResolveEidoscBundleAsset(release, platform);

        Assert.Equal("eidosc-v0.3.3-alpha.1-win-x64.zip", asset.Name);
    }

    [Theory]
    [InlineData("win-x64", "eidosc-1.10.0-windows-x64.zip", @".\Enable-Eidos.ps1")]
    [InlineData("linux-x64", "eidosc-1.10.0-linux-x64.tar.gz", "EIDOS_SYSROOT=\"$PWD\" EIDOS_RUNTIME_ROOT=\"$PWD\" ./bin/eidosc doctor")]
    [InlineData("linux-arm64", "eidosc-1.10.0-linux-arm64.tar.gz", "EIDOS_SYSROOT=\"$PWD\" EIDOS_RUNTIME_ROOT=\"$PWD\" ./bin/eidosc doctor")]
    public void ResolveToolchainManifestAsset_StandaloneSdkExplainsHowToRunIt(string rid, string name, string command)
    {
        var locator = new ReleaseAssetLocator();
        var platform = PlatformContext.FromRid(rid);
        var release = ReleaseWithAssets(
            "Eidos-1.10.0-website.zip", "eidos-ide-win32-x64-1.10.0.vsix",
            "eidosc-1.10.0-linux-arm64.tar.gz", "eidosc-1.10.0-linux-x64.tar.gz",
            "eidosc-1.10.0-windows-x64.zip", "SHA256SUMS.txt");

        var error = Assert.Throws<EidosupException>(() => locator.ResolveToolchainManifestAsset(release, platform));

        Assert.Equal(EidosupErrorCode.MissingReleaseAsset, error.Code);
        Assert.Equal(EidosupExitCodes.MissingAsset, error.ExitCode);
        Assert.Contains(name, error.Message);
        Assert.Contains($"eidos-toolchain-v1.10.0-{rid}.json", error.Message);
        Assert.Contains("SHA256SUMS.txt", error.Hint);
        Assert.Contains(command, error.Hint);
    }

    [Theory]
    [InlineData("win-x64", "eidosc-1.10.0-linux-x64.tar.gz")]
    [InlineData("win-arm64", "eidosc-1.10.0-windows-x64.zip")]
    [InlineData("osx-arm64", "eidosc-1.10.0-linux-arm64.tar.gz")]
    [InlineData("linux-x64", "eidosc-1.10.1-linux-x64.tar.gz")]
    [InlineData("linux-x64", "eidosc-1.10.0-linux-X64.tar.gz")]
    [InlineData("linux-x64", "eidosc-1.10.0-linux-x64.tar.gz", "eidosc-v1.10.0-linux-x64.zip")]
    public void ResolveToolchainManifestAsset_OtherAssetsKeepOriginalError(string rid, params string[] assets)
    {
        var locator = new ReleaseAssetLocator();
        var platform = PlatformContext.FromRid(rid);
        var release = ReleaseWithAssets(assets);

        var error = Assert.Throws<EidosupException>(() => locator.ResolveToolchainManifestAsset(release, platform));

        Assert.Equal(EidosupErrorCode.MissingReleaseAsset, error.Code);
        Assert.Equal(EidosupExitCodes.MissingAsset, error.ExitCode);
        Assert.Equal($"Release 'eidosc-v1.10.0' does not contain asset 'eidos-toolchain-v1.10.0-{rid}.json'.", error.Message);
        Assert.Equal("Select a release that publishes a signed component manifest for the detected host RID.", error.Hint);
    }

    [Fact]
    public void ResolveToolchainManifestAsset_HintDoesNotInventMissingChecksumFile()
    {
        var locator = new ReleaseAssetLocator();
        var release = ReleaseWithAssets("eidosc-1.10.0-windows-x64.zip");
        var platform = PlatformContext.FromRid("win-x64");

        var error = Assert.Throws<EidosupException>(() => locator.ResolveToolchainManifestAsset(release, platform));

        Assert.Contains("SHA-256", error.Hint);
        Assert.DoesNotContain("SHA256SUMS.txt", error.Hint);
        Assert.Contains(@".\Enable-Eidos.ps1", error.Hint);
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void ResolveToolchainManifestAsset_ManagedManifestStillRequiresOriginalChecksum(bool alsoStandalone)
    {
        var locator = new ReleaseAssetLocator();
        var platform = PlatformContext.FromRid("win-x64");
        var release = alsoStandalone
            ? ReleaseWithAssets("eidosc-1.10.0-windows-x64.zip", "SHA256SUMS.txt", "eidos-toolchain-v1.10.0-win-x64.json")
            : ReleaseWithAssets("eidos-toolchain-v1.10.0-win-x64.json");
        var manifest = release.Assets[^1];

        Assert.Same(manifest, locator.ResolveToolchainManifestAsset(release, platform));
        var error = Assert.Throws<EidosupException>(() => locator.ResolveChecksumAsset(release));
        Assert.Equal(EidosupErrorCode.MissingReleaseAsset, error.Code);
        Assert.Contains("'SHA256SUMS'", error.Message);

        var checksum = new EidosReleaseAsset("SHA256SUMS", "https://example.invalid/SHA256SUMS");
        var complete = release with { Assets = [.. release.Assets, checksum] };
        Assert.Same(manifest, locator.ResolveToolchainManifestAsset(complete, platform));
        Assert.Same(checksum, locator.ResolveChecksumAsset(complete));
    }

    private static EidosReleaseInfo ReleaseWithAssets(params string[] names) =>
        new("eidosc-v1.10.0", "1.10.0", false, false, null,
            names.Select(name => new EidosReleaseAsset(name, $"https://example.invalid/{name}")).ToArray());

    [Theory]
    [InlineData("0.4.0-alpha.2", "0.4.0-alpha.2")]
    [InlineData("v0.4.0-alpha.2", "0.4.0-alpha.2")]
    [InlineData("eidosc-v0.4.0-alpha.2", "0.4.0-alpha.2")]
    public void NormalizeVersion_AcceptsOnlyDocumentedPrefixes(string input, string expected)
    {
        Assert.Equal(expected, ReleaseAssetLocator.NormalizeVersion(input));
    }

    [Theory]
    [InlineData("V0.4.0-alpha.2")]
    [InlineData("eidosc-0.4.0-alpha.2")]
    [InlineData("0.4/escape")]
    public void NormalizeVersion_RejectsInvalidOrUnsafeInput(string input)
    {
        Assert.Throws<FormatException>(() => ReleaseAssetLocator.NormalizeVersion(input));
    }
}
