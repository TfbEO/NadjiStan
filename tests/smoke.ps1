#requires -Version 7
$ErrorActionPreference = 'Stop'
$base = 'http://127.0.0.1:18088/api/v1'
function Invoke-MarketRequest($method,$path,$key='',$payload=$null,$expected=200) {
    $params = @{ Method=$method; Uri="$base/$path"; NoProxy=$true; SkipHttpErrorCheck=$true; TimeoutSec=10 }
    if ($key) { $params.Headers=@{ Authorization="Bearer $key" } }
    if ($payload -is [byte[]]) { $params.Body=$payload; $params.ContentType='image/png' }
    elseif ($payload) { $params.Body=($payload | ConvertTo-Json); $params.ContentType='application/json; charset=utf-8' }
    $res=Invoke-WebRequest @params
    if ($res.StatusCode -ne $expected) { throw "$method $path expected $expected got $($res.StatusCode) $($res.Content)" }
    if ($expected -lt 400 -and $res.Headers['Content-Type'] -match 'json') { $res.Content | ConvertFrom-Json }
}
function New-TestSession($name) {
    $data=@{name=$name;email="$name@example.test";password=[guid]::NewGuid().ToString()}
    $null=Invoke-MarketRequest POST register '' $data
    (Invoke-MarketRequest POST login '' $data).token
}
$locations=@(Invoke-MarketRequest GET locations)
if ($locations.Count -ne 143 -or ($locations.region | Sort-Object -Unique).Count -ne 12) {throw 'locations'}
if (@($locations | Where-Object city -eq 'Istočno Sarajevo').Count -ne 6) {throw 'Istočno Sarajevo'}
$owner=New-TestSession owner
$buyer=New-TestSession buyer
$other=New-TestSession other
$data=@{location_id=1;title='Stan u centru';description='Blizu parka';offer='rent';category='apartment';price_bam=550;rooms=2;area_m2=51;floor=3;parking=$true;furnished=$true;heating='plin'}
Invoke-MarketRequest POST listings '' $data 401
$id=(Invoke-MarketRequest POST listings $owner $data).id
$item="listings/$id"
Invoke-MarketRequest PUT $item $other $data 404
if ((Invoke-MarketRequest GET 'listings?offer=rent&max_price=600&parking=true').id -ne $id) {throw 'filter'}
if (Invoke-MarketRequest GET 'listings?max_price=500') {throw 'price'}
Invoke-MarketRequest POST "$item/photos" $owner ([byte[]](1,2,3)) 400
$png=[Convert]::FromBase64String('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=')
$photo=(Invoke-MarketRequest POST "$item/photos" $owner $png).id
Invoke-MarketRequest GET "photos/$photo"
Invoke-MarketRequest DELETE "photos/$photo" $other $null 404
Invoke-MarketRequest DELETE "photos/$photo" $owner $null 204
$tid=(Invoke-MarketRequest POST "$item/threads" $buyer).id
$chat="threads/$tid/messages"
$msg=@{body='Može li obilazak?'}
$review=@{body='Odlična komunikacija';rating=5}
Invoke-MarketRequest POST "$item/feedback" $buyer $review 403
$first=(Invoke-MarketRequest POST $chat $buyer $msg).id
Invoke-MarketRequest GET $chat $other $null 404
Invoke-MarketRequest POST $chat $other $msg 404
if ((Invoke-MarketRequest GET threads $owner).id -ne $tid) {throw 'inbox'}
$reply=(Invoke-MarketRequest POST $chat $owner @{body='Može'}).id
if ((Invoke-MarketRequest GET "${chat}?after=$first" $buyer).id -ne $reply) {throw 'cursor'}
$null=Invoke-MarketRequest POST "$item/feedback" $buyer $review
Invoke-MarketRequest POST "$item/feedback" $buyer $review 409
$null=Invoke-MarketRequest POST "$item/feedback" $other $msg
if (@(Invoke-MarketRequest GET "$item/feedback").Count -ne 2) {throw 'feedback'}
$data.offer='sale'
$null=Invoke-MarketRequest PUT $item $owner $data
if ((Invoke-MarketRequest GET $item).offer -ne 'sale') {throw 'edit'}
Invoke-MarketRequest DELETE $item $owner $null 204
Invoke-MarketRequest GET $item '' $null 404
Invoke-MarketRequest POST logout $owner $null 204
Invoke-MarketRequest GET mine $owner $null 401
'PASS'
