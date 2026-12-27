using System.IO.Enumeration;

namespace Eidosup.Installation;

public sealed record CacheCleanResult(long BytesBefore, long BytesAfter, int FilesRemoved, bool DryRun);

public sealed class ArtifactCacheManager
{
    private static readonly EnumerationOptions RecursiveEnumeration = new()
    {
        RecurseSubdirectories = true,
        IgnoreInaccessible = false,
        ReturnSpecialDirectories = false,
        AttributesToSkip = FileAttributes.ReparsePoint
    };

    private static readonly EnumerationOptions TopLevel = new()
    {
        IgnoreInaccessible = false,
        AttributesToSkip = FileAttributes.ReparsePoint
    };

    public CacheCleanResult Clean(ToolInstallLayout layout, long? maximumBytes, bool all, bool dryRun)
    {
        if (!all && maximumBytes is null)
        {
            throw new ArgumentException("Specify --all or --max-size.");
        }

        if (maximumBytes < 0)
        {
            throw new ArgumentOutOfRangeException(nameof(maximumBytes));
        }

        var offlineRoot = Path.Combine(layout.DownloadDirectory, "offline");
        var entries = EnumerateFiles(layout.CacheDirectory, RecursiveEnumeration, includePartial: all)
            .Concat(EnumerateOfflineEntries(offlineRoot))
            .ToArray();
        var before = entries.Sum(static entry => entry.Size);
        var target = all ? 0 : maximumBytes!.Value;
        if (before > target || all)
        {
            Array.Sort(entries, static (left, right) =>
            {
                var order = left.LastUsedUtc.CompareTo(right.LastUsedUtc);
                return order != 0 ? order : StringComparer.Ordinal.Compare(left.Path, right.Path);
            });
        }

        var remaining = before;
        var removed = 0;
        foreach (var entry in entries)
        {
            if (!all && remaining <= target)
            {
                break;
            }

            remaining -= entry.Size;
            removed += entry.FileCount;
            if (!dryRun)
            {
                DeleteEntry(entry);
            }
        }

        if (!dryRun)
        {
            DeleteEmptyDirectories(layout.CacheDirectory);
            DeleteEmptyDirectories(offlineRoot);
        }

        return new CacheCleanResult(before, remaining, removed, dryRun);
    }

    private static IEnumerable<CacheEntry> EnumerateFiles(
        string root,
        EnumerationOptions options,
        bool includePartial)
    {
        if (!Directory.Exists(root))
        {
            return [];
        }

        return new FileSystemEnumerable<CacheEntry>(
            root,
            static (ref FileSystemEntry file) =>
                new(file.ToFullPath(), file.Length, 1, file.LastAccessTimeUtc.UtcDateTime, IsDirectory: false),
            options)
        {
            ShouldIncludePredicate = (ref FileSystemEntry file) =>
                !file.IsDirectory && (includePartial || !file.FileName.EndsWith(".partial", StringComparison.Ordinal))
        };
    }

    private static IEnumerable<CacheEntry> EnumerateOfflineEntries(string root)
    {
        if (!Directory.Exists(root))
        {
            yield break;
        }

        foreach (var path in Directory.EnumerateDirectories(root, "*", TopLevel))
        {
            // Listing a directory can update its access time, even during a dry run.
            // Import and export mark index.json. Reading an asset also counts as use.
            var files = new FileSystemEnumerable<(long Size, DateTime Used)>(
                path,
                static (ref FileSystemEntry file) => (file.Length, file.LastAccessTimeUtc.UtcDateTime),
                RecursiveEnumeration)
            {
                ShouldIncludePredicate = static (ref FileSystemEntry file) => !file.IsDirectory
            };
            var lastUsed = DateTime.MinValue;
            long size = 0;
            var count = 0;
            foreach (var (length, used) in files)
            {
                size = checked(size + length);
                count++;
                if (used > lastUsed)
                {
                    lastUsed = used;
                }
            }

            yield return new CacheEntry(Path.GetFullPath(path), size, count, lastUsed, IsDirectory: true);
        }

        foreach (var entry in EnumerateFiles(root, TopLevel, includePartial: true))
        {
            yield return entry;
        }
    }

    private static void DeleteEntry(CacheEntry entry)
    {
        if (entry.IsDirectory)
        {
            if (Directory.Exists(entry.Path))
            {
                Directory.Delete(entry.Path, recursive: true);
            }

            return;
        }

        File.Delete(entry.Path);
    }

    private static void DeleteEmptyDirectories(string root)
    {
        if (!Directory.Exists(root))
        {
            return;
        }

        foreach (var directory in Directory.EnumerateDirectories(root, "*", RecursiveEnumeration)
                     .OrderByDescending(static path => path.Length))
        {
            if (!Directory.EnumerateFileSystemEntries(directory).Any())
            {
                Directory.Delete(directory);
            }
        }
    }

    private sealed record CacheEntry(
        string Path,
        long Size,
        int FileCount,
        DateTime LastUsedUtc,
        bool IsDirectory);
}
