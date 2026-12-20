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
function Get-MailToken($email,$purpose) {
    $url='http://127.0.0.1:18026/api/v1'
    for ($i=0;$i -lt 30;$i++){
        $messages=(Invoke-RestMethod -NoProxy "$url/messages").messages
        foreach ($m in $messages) {
            if ($m.To[0].Address -eq $email) {
                $message=Invoke-RestMethod -NoProxy "$url/message/$($m.ID)"
                if ($message.Text -match "/$purpose#token=([0-9a-f-]+)") {return $Matches[1]}
            }
        }
        Start-Sleep -Milliseconds 200
    }
    throw "Mail missing $purpose"
}
function New-TestSession($name) {
    $data=@{name=$name;email="$name@example.test";password=[guid]::NewGuid().ToString()}
    $null=Invoke-MarketRequest POST register '' $data
    Invoke-MarketRequest POST login '' $data 403
    $code=Get-MailToken $data.email verify
    Invoke-MarketRequest POST verify '' @{token=$code} 204
    Invoke-MarketRequest POST verify '' @{token=$code} 400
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
Invoke-MarketRequest POST "$item/photos" $owner ([byte[]]::new(65536)) 400
$photo=(Invoke-MarketRequest POST "$item/photos" $owner $png).id
Invoke-MarketRequest GET "photos/$photo"
Invoke-MarketRequest POST "$item/photos" $other $png 404
Invoke-MarketRequest POST "$item/photos" '' $png 401
Invoke-MarketRequest DELETE "photos/$photo" $other $null 404
Invoke-MarketRequest DELETE "photos/$photo" $owner $null 204
Invoke-MarketRequest GET "photos/$photo" '' $null 404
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

$data.offer='daily'
$data.lat=44.81
$data.lon=15.87
$daily=(Invoke-MarketRequest POST listings $owner $data).id
$map='listings?south=44&north=45&west=15&east=16'
if ((Invoke-MarketRequest GET $map).id -ne $daily) {throw 'map'}
Invoke-MarketRequest GET 'listings?west=16' '' $null 400
$calendar="listings/$daily/calendar"
$stay=@{check_in='2090-02-10';check_out='2090-02-13'}
Invoke-MarketRequest POST $calendar $buyer $stay 404
$block=(Invoke-MarketRequest POST $calendar $owner $stay).id
Invoke-MarketRequest POST $calendar $owner $stay 409
if ((Invoke-MarketRequest GET $calendar).id -ne $block) {throw 'calendar'}
if (Invoke-MarketRequest GET 'listings?check_in=2090-02-11&check_out=2090-02-14') {throw 'overlap'}
if ((Invoke-MarketRequest GET 'listings?check_in=2090-02-13&check_out=2090-02-14').id -ne $daily) {throw 'checkout'}
Invoke-MarketRequest DELETE "calendar/$block" $buyer $null 404
Invoke-MarketRequest DELETE "calendar/$block" $owner $null 204
$agency=Invoke-MarketRequest POST agency $owner @{legal_name='Test Agency';registration='1234567890123'}
if ($agency.status -ne 'pending') {throw 'pending'}
Invoke-MarketRequest PUT "admin/agencies/$($agency.account_id)" $owner @{verified=$true} 403
if (Invoke-MarketRequest GET 'listings?verified_agency=true') {throw 'unapproved'}
Invoke-MarketRequest POST google '' @{credential='invalid'} 503
. "$PSScriptRoot/community.ps1"
Invoke-MarketRequest POST logout $owner $null 204
Invoke-MarketRequest GET mine $owner $null 401
'PASS'
