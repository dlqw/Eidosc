"""Compare every historical transition and a sample of future rules."""
import io
import subprocess
import sys
from datetime import datetime, timedelta, timezone
from zipfile import ZipFile
from zoneinfo import ZoneInfo, _common

epoch = datetime(1970, 1, 1, tzinfo=timezone.utc)
dates = {datetime(year, month, 15, tzinfo=timezone.utc)
         for year in (1800, 1900, 1970, 2000, 2026, 2027, 2038, 2100, 2400, 9998)
         for month in range(1, 13)}
with ZipFile(sys.argv[1]) as wheel, subprocess.Popen([sys.argv[2]], stdin=subprocess.PIPE, text=True) as process:
    for path in sorted(wheel.namelist()):
        data = wheel.read(path)
        if not data.startswith(b"TZif"):
            continue
        name = path.removeprefix("tzdata/zoneinfo/")
        zone = ZoneInfo.from_file(io.BytesIO(data), key=name)
        stamps = _common.load_data(io.BytesIO(data))[1]
        checks = dates | {epoch + timedelta(seconds=t, milliseconds=delta)
                          for t in stamps for delta in (-1, 0, 1)}
        for utc in sorted(checks):
            delta = utc - epoch
            millis = delta // timedelta(milliseconds=1)
            offset = int(utc.astimezone(zone).utcoffset().total_seconds())
            print(name, millis, offset, file=process.stdin)
    process.stdin.close()
    sys.exit(process.wait())
