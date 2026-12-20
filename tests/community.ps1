# Run from smoke.ps1 against the isolated nadjistancheck stack.
function Send-Frame($socket,$object){
    $bytes=[Text.Encoding]::UTF8.GetBytes(($object | ConvertTo-Json -Compress))
    $socket.SendAsync([ArraySegment[byte]]::new($bytes),[Net.WebSockets.WebSocketMessageType]::Text,$true,[Threading.CancellationToken]::None).GetAwaiter().GetResult() | Out-Null
}
function Read-Frame($socket){
    $buffer=[byte[]]::new(16384)
    $timeout=[Threading.CancellationTokenSource]::new(5000)
    $result=$socket.ReceiveAsync([ArraySegment[byte]]::new($buffer),$timeout.Token).GetAwaiter().GetResult()
    if (!$result.EndOfMessage -or !$result.Count){throw 'closed'}
    [Text.Encoding]::UTF8.GetString($buffer,0,$result.Count) | ConvertFrom-Json
}
function New-ChatSocket($key,$thread){
    $ws=[Net.WebSockets.ClientWebSocket]::new()
    $ws.ConnectAsync([uri]"ws://127.0.0.1:18088/api/v1/threads/$thread/ws",[Threading.CancellationToken]::None).GetAwaiter().GetResult() | Out-Null
    Send-Frame $ws @{token=$key;after=0}
    $ws
}
$thread=(Invoke-MarketRequest POST "listings/$daily/threads" $buyer).id
$left=New-ChatSocket $buyer $thread
$right=New-ChatSocket $owner $thread
if ((Read-Frame $left).type -ne 'ready' -or (Read-Frame $right).type -ne 'ready'){throw 'handshake'}
Send-Frame $left @{body='WebSocket čć'}
$received=(Read-Frame $right).message
if ($received.body -ne 'WebSocket čć' -or (Read-Frame $left).message.id -ne $received.id){throw 'delivery'}
$third=New-ChatSocket $other $thread
$denied=$false
try { $null=Read-Frame $third } catch { $denied=$true }
if (!$denied){throw 'unauthorized socket'}
$left.Dispose()
$right.Dispose()
$third.Dispose()
$alert=@(Invoke-MarketRequest GET notifications $owner)[0]
if($alert.kind -ne 'message' -or $alert.resource_id -ne $thread){throw 'notification'}
Invoke-MarketRequest PUT "notifications/$($alert.id)/read" $other $null 404
Invoke-MarketRequest PUT "notifications/$($alert.id)/read" $owner $null 204
if (!(@(Invoke-MarketRequest GET notifications $owner)[0].seen)){throw 'read'}
Invoke-MarketRequest PUT "favorites/$daily" $buyer $null 204
Invoke-MarketRequest PUT "favorites/$daily" $buyer $null 204
if (@(Invoke-MarketRequest GET favorites $buyer).Count -ne 1 -or (Invoke-MarketRequest GET favorites $other)){throw 'favorites'}
$data.price_bam=600
$null=Invoke-MarketRequest PUT "listings/$daily" $owner $data
if (@(Invoke-MarketRequest GET notifications $buyer)[0].kind -ne 'price'){throw 'price alert'}
Invoke-MarketRequest DELETE "favorites/$daily" $buyer $null 204
$saved=Invoke-MarketRequest POST searches $buyer @{name='Vikend';filters=@{offer='daily';min_price=500}}
if ((Invoke-MarketRequest GET "searches/$($saved.id)/results" $buyer).id -ne $daily){throw 'saved'}
Invoke-MarketRequest GET "searches/$($saved.id)/results" $other $null 404
Invoke-MarketRequest DELETE "searches/$($saved.id)" $other $null 404
Invoke-MarketRequest DELETE "searches/$($saved.id)" $buyer $null 204

$comment=Invoke-MarketRequest POST "listings/$daily/feedback" $other @{body='Spam'}
$report=Invoke-MarketRequest POST reports $owner @{kind='feedback';target=$comment.id;reason='Spam'}
Invoke-MarketRequest GET admin/reports $other $null 403
Invoke-MarketRequest PUT "admin/reports/$($report.id)" $buyer @{decision='remove'} 403
docker compose -p nadjistancheck exec -T db psql -v ON_ERROR_STOP=1 -U nadjistan -d nadjistan -c "UPDATE accounts SET is_admin=true WHERE email='buyer@example.test';"
if ($LASTEXITCODE){throw 'admin fixture'}
if ((Invoke-MarketRequest GET admin/reports $buyer).id -ne $report.id){throw 'queue'}
$null=Invoke-MarketRequest PUT "admin/reports/$($report.id)" $buyer @{decision='remove'}
Invoke-MarketRequest PUT "admin/reports/$($report.id)" $buyer @{decision='dismiss'} 404
if(Invoke-MarketRequest GET "listings/$daily/feedback"){throw 'moderation'}
$null=Invoke-MarketRequest PUT "admin/agencies/$($agency.account_id)" $buyer @{verified=$true}
if (!(Invoke-MarketRequest GET "listings/$daily").verified_agency){throw 'agency approval'}
$report=Invoke-MarketRequest POST reports $buyer @{kind='listing';target=$daily;reason='Spam'}
$null=Invoke-MarketRequest PUT "admin/reports/$($report.id)" $buyer @{decision='remove'}
Invoke-MarketRequest GET "listings/$daily" '' $null 404
$report=Invoke-MarketRequest POST reports $owner @{kind='account';target=$comment.author;reason='Spam'}
$null=Invoke-MarketRequest PUT "admin/reports/$($report.id)" $buyer @{decision='suspend'}
Invoke-MarketRequest GET mine $other $null 401

Invoke-MarketRequest POST password/forgot '' @{email='missing@example.test'} 202
Invoke-MarketRequest POST password/forgot '' @{email='buyer@example.test'} 202
$reset=Get-MailToken buyer@example.test reset
$password=[guid]::NewGuid().ToString()
Invoke-MarketRequest POST password/reset '' @{token=$reset;password=$password} 204
Invoke-MarketRequest POST password/reset '' @{token=$reset;password=$password} 400
Invoke-MarketRequest GET mine $buyer $null 401
if (!(Invoke-MarketRequest POST login '' @{email='buyer@example.test';password=$password}).token){throw 'reset'}
$spec=Invoke-RestMethod -NoProxy 'http://127.0.0.1:18088/openapi.json'
if ($spec.openapi -ne '3.0.3' -or !$spec.paths.'/threads/{id}/ws'.get){throw 'spec'}
$limited=$false
for ($i=0;$i -lt 28;$i++){
    $probe=Invoke-WebRequest -NoProxy "$base/verify" -Method Post -ContentType application/json -Body '{"token":"invalid"}' -SkipHttpErrorCheck
    if ($probe.StatusCode -eq 429){$limited=$true;break}
    if ($probe.StatusCode -ne 400){throw 'quota probe'}
}
if (!$limited){throw 'missing limit'}
'Community PASS'
