#requires -Version 7
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
function Invoke-TestDb($sql){
    docker compose -p nadjistancheck exec -T db psql -X -v ON_ERROR_STOP=1 -U nadjistan -d nadjistan -Atq -c $sql
}
$origin='http://127.0.0.1:18088'
# Insert a legacy bytea row, then run the same conversion used during upgrades.
$photo=Invoke-TestDb "WITH home AS (INSERT INTO listings(owner_id,location_id,title,description,category,offer,price_bam,area_m2,rooms,floor,furnished,heating,parking) SELECT id,1,'Fixture','Test','apartment','rent',400,50,2,1,true,'gas',false FROM accounts WHERE email='owner@example.test' RETURNING id) INSERT INTO photos(listing_id,data) SELECT id,decode('ffd8ffe000104a46494600010100000100010000ffd9','hex') FROM home RETURNING id"
if (!$photo){throw 'Missing fixture'}
docker compose -p nadjistancheck restart api
for ($i=0;$i -lt 30;$i++){
    try { $null=Invoke-RestMethod -NoProxy "$origin/health" -TimeoutSec 3; break } catch { Start-Sleep -Seconds 1 }
}
$hash=Invoke-TestDb "SELECT checksum FROM photos WHERE id=$photo AND data IS NULL AND object_key IS NOT NULL"
$bytes=(Invoke-WebRequest -NoProxy "$origin/api/v1/photos/$photo").Content
if (!$hash -or $hash -ne [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes))) {throw 'Photo integrity'}
if ((Invoke-WebRequest -NoProxy "$origin/metrics" -SkipHttpErrorCheck).StatusCode -ne 404){throw 'Public metrics'}
docker compose -p nadjistancheck exec -T monitor promtool check config /etc/prometheus/prometheus.yml
docker compose -p nadjistancheck exec -T backup sh /opt/runner.sh once
docker compose -p nadjistancheck exec -T db createdb -U nadjistan restore_test
docker compose -p nadjistancheck exec -T backup sh -ec 'restic check --read-data && restic restore latest --target /tmp/restore --verify && cd /tmp/restore/work && pg_restore --exit-on-error --no-owner -d restore_test database.dump'
$restored=docker compose -p nadjistancheck exec -T db psql -U nadjistan -d restore_test -Atq -c "SELECT checksum FROM photos WHERE id=$photo"
$actual=docker compose -p nadjistancheck exec -T backup sh -ec 'cd /tmp/restore/work; sha256sum photos/*.jpg'
if ($restored -ne $hash -or !($actual -match $hash)){throw 'Restore mismatch'}
$monitor="http://127.0.0.1:19090/api/v1/query?query=nadji_backup_last_success"
for ($i=0;$i -lt 30;$i++){
    $stats=(Invoke-RestMethod -NoProxy $monitor).data.result
    if ($stats.Count -gt 0 -and [long]$stats[0].value[1] -gt 0){break}
    Start-Sleep -Seconds 1
}
if ($i -eq 30){throw 'Backup metric missing'}
# A changed checksum must fail the scheduled job and preserve the last good copy.
Invoke-TestDb "UPDATE photos SET checksum=repeat('0',64) WHERE id=$photo"
try {
    docker compose -p nadjistancheck exec -T backup sh -ec 'if sh /opt/runner.sh once; then exit 1; fi; grep -qx 1 /status/failed'
} finally {
    Invoke-TestDb "UPDATE photos SET checksum='$hash' WHERE id=$photo"
}
docker compose -p nadjistancheck exec -T backup sh /opt/runner.sh once
docker compose -p nadjistancheck exec -T backup grep -qx 0 /status/failed
'Storage migration, Prometheus, corruption handling and restore PASS'
