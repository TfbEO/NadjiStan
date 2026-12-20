# NađiStan

Rust, Axum, SQLx i PostgreSQL 17. Docker Compose pokreće lokalni razvojni API i bazu. Frontend je zaseban projekat. Potreban je Docker s Linux kontejnerima.

## Prvo pokretanje

Iz korijena projekta u PowerShellu generiši lokalnu lozinku samo jednom. Promjena .env ne mijenja lozinku u već inicijalizovanoj bazi.

```powershell
if (!(Test-Path .env)) { "DB_PASSWORD=$([guid]::NewGuid().ToString('N'))" | Set-Content -Encoding ascii .env }
docker compose up --build -d --wait
Invoke-RestMethod http://127.0.0.1:8088/health
```

Na Linuxu koristi `test -f .env || echo "DB_PASSWORD=$(openssl rand -hex 32)" > .env`, zatim istu Compose komandu. API primjenjuje SQL migracije pri pokretanju. Dodaj nove migracije u migrations, sačuvaj postojeće nepromijenjene. Baza je dostupna samo u Docker mreži. `docker compose down` čuva podatke u volumenu pgdata.

Za drugi frontend origin dodaj npr. `FRONTEND_ORIGIN=http://localhost:3000` u .env i ponovo pokreni Compose. Podrazumijevani origin je http://localhost:5173. API_PORT mijenja lokalni port.

## Swagger, razvojna pošta i produkcija

Pokreni `docker compose --profile docs up --build -d --wait` i otvori [Swagger UI](http://127.0.0.1:8089), [OpenAPI](http://127.0.0.1:8088/openapi.json) i [Mailpit](http://127.0.0.1:8026). Swaggerov server je lokalna razvojna adresa. Pri drugom portu koristi odgovarajuću bazu URL-a. Servisi za razvoj su vezani na loopback. Za produkciju slijedi [upute za operatera](deploy/README.md).

### Potvrda adrese i promjena lozinke

Registracija šalje link na FRONTEND_ORIGIN/verify#token=… . Frontend preuzima token iz fragmenta, uklanja ga iz URL-a i nakon korisnikove potvrde šalje POST /verify sa `{"token":"…"}` (204). Link važi 24 sata. Prijava s tačnom lozinkom prije potvrde vraća 403. POST /verify/resend sa `{"email":"ime@example.com"}` ponavlja slanje, uključujući za stare lokalne račune. Migracija 004 odjavljuje postojeće nepotvrđene korisnike. Potvrđeni Google računi ostaju aktivni.

POST /password/forgot prima isti e-mail i vraća 202 neovisno o postojanju računa. Za potvrđeni lokalni račun šalje FRONTEND_ORIGIN/reset#token=… . POST /password/reset prima `{"token":"…","password":"nova-duga-lozinka"}`. Link važi 20 minuta. Uspjeh vraća 204 i opoziva sve sesije. Linkovi su jednokratni, slanje najviše jednom u minuti po računu i svrsi. Mailpit prikazuje razvojne poruke. Stranice /reset i /verify radi frontend.

### Chat uživo

Otvori `ws://127.0.0.1:8088/api/v1/threads/{id}/ws` (u produkciji wss). U prvih pet sekundi pošalji `{"token":"…","after":0}` bez prefiksa Bearer. Sačekaj `{"type":"ready"}`. Server vraća historiju poslije after, zatim događaje `{"type":"message","message":{...}}`. Šalji `{"body":"Pozdrav!"}`. Čuvaj posljednji id primljene poruke, ukloni duplikate po id i pri ponovnom povezivanju pošalji taj id u after. Kod prekida provjeri sesiju. HTTP historija ostaje dostupna. Sesija se provjerava i pri svakom slanju i učitavanju.

### Privatne kolekcije i moderacija

- PUT i DELETE /favorites/{id} koriste ID oglasa. GET /favorites vraća do 30 aktivnih favorita.
- POST /searches prima npr. `{"name":"Centar","filters":{"city":"Sarajevo","max_price":900}}`. Koristi GET /searches, GET /searches/{id}/results i DELETE /searches/{id}. Pretrage se osvježavaju na zahtjev. Za sljedeću stranicu pošalji before s posljednjim id.
- GET /notifications vraća 50 zapisa uz before. PUT /notifications/{id}/read označava obavijest pročitanom. resource_id označava razgovor za message, oglas za feedback i price, račun za agency. To su obavijesti u aplikaciji.
- POST /reports prima `{"kind":"feedback","target":12,"reason":"Spam"}`. Dostupni su listing, feedback i account. GET /admin/reports vraća prijave i evidenciju odluka uz before. PUT /admin/reports/{id} prima `{"decision":"remove"}`. Za sadržaj koristi remove, za račun suspend ili restore, za odbacivanje dismiss. Odluka se donosi jednom. Za obnovu računa otvori novu prijavu. Obnova ne aktivira ranije zatvorene oglase.

## Ugovor s frontendom

Baza URL-a je http://127.0.0.1:8088/api/v1. Koristi JSON osim za slike. Za privatne pozive pošalji zaglavlje `Authorization: Bearer <token>`. Token važi 7 dana. Tekst korisnika prikazuj kao običan tekst. Provjeri HTTP status prije parsiranja odgovora. Brisanje i odjava vraćaju 204 bez sadržaja. Uspješni JSON pozivi vraćaju 200. Mogući su 400 za neispravne podatke, 401 za sesiju, 403 za nedozvoljenu recenziju, 404 za nepostojeći ili nedostupan resurs, 409 za duplikat, 413 za veličinu, 422 za tipove i 429 za zauzete resurse. Greške ekstrakcije mogu biti običan tekst.

| Metoda i putanja | Pristup i ponašanje |
|---|---|
| POST /register | Javno. Pošalji name, email, password (12–128 bajtova). Vraća id. |
| POST /login | Javno. Pošalji email i password. Vraća id i token. |
| POST /logout | Poništava trenutni token. |
| GET /locations | Javno. Niz objekata id, region, city, municipality. Grupisati tim redom od regiona. Koristiti id za location_id. |
| GET /listings | Javno. Do 30 aktivnih oglasa, najnoviji prvi. Za dalje pošalji before s posljednjim id. |
| GET /listings/{id} | Javno. Polja iz primjera uz id, owner_id, owner_name, created_at, active, region, city, municipality i photos (niz ID-eva). |
| GET /mine | Vlastiti oglasi uključujući zatvorene, 30 po stranici uz before. |
| POST /listings | Prijavljeni korisnik odmah objavljuje oglas. Vraća id. |
| PUT /listings/{id} | Vlasnik zamjenjuje sva polja iz primjera na aktivnom oglasu. |
| DELETE /listings/{id} | Vlasnik trajno zatvara oglas. Historija razgovora ostaje čitljiva. |
| POST /listings/{id}/photos | Vlasnik šalje jednu binarnu sliku kao tijelo zahtjeva, do 6 MiB, JPEG/PNG/WebP, do 4500 px po osi i 12 slika. Vraća id. |
| GET /photos/{id} | Javni JPEG za aktivan oglas, do 1800 px po osi. Prva slika je naslovna. |
| DELETE /photos/{id} | Samo vlasnik. |
| POST /listings/{id}/threads | Prijavljeni korisnik otvara razgovor s vlasnikom. Ponovni poziv vraća isti id. |
| GET /threads | Lični inbox po 50 razgovora (offset=0,50,100…) s id, listing_id, buyer, owner_id, title, active, peer_name, last_message_id. |
| POST /threads/{id}/messages | Učesnici šalju JSON s poljem body do 2000 znakova dok je oglas aktivan. |
| GET /threads/{id}/messages?after=0 | Samo učesnici. Do 100 poruka uzlazno, polja id, thread_id, author, body, created_at. Za osvježenje pošalji posljednji primljeni id svakih nekoliko sekundi. |
| POST /listings/{id}/feedback | Prijavljeni šalju body do 2000 znakova za javni komentar. Dodaj rating od 1 do 5 za recenziju oglasa. Jedna po zainteresovanom korisniku nakon obostrane komunikacije, moguća i nakon zatvaranja. |
| GET /listings/{id}/feedback?after=0 | Javno, do 100 stavki po pozivu. rating je null za komentar. |

### Primjer objave

```json
{
  "location_id": 1, "title": "Dvosoban stan u Bihaću",
  "description": "Treći sprat, blizu parka.",
  "category": "apartment", "offer": "rent", "price_bam": 550,
  "area_m2": 51, "rooms": 2, "floor": 3,
  "furnished": true, "heating": "plin", "parking": true
}
```

Cijena je u cijelim KM po noćenju za daily, mjesečno za rent ili ukupno za sale. Kategorije su studio, apartment, duplex i penthouse. Površina i broj soba su pozitivni cijeli brojevi. Naslov ima do 120 znakova, opis do 5000, grijanje do 80.

Primjer pretrage je `GET /listings?offer=rent&city=Sarajevo&max_price=900&min_area=40&rooms=2&parking=true`. Ostali filteri su region, location_id, category, min_price, max_area, furnished i q (dio naslova ili opisa). Koristi URLSearchParams za ispravno kodiranje.

## Dnevni najam i mapa

Za stan na dan koristi `offer=daily`. Vlasnik nakon dogovora u chatu blokira termin putem POST /listings/{id}/calendar sa JSON tijelom `{"check_in":"2030-07-01","check_out":"2030-07-05"}`. API vraća id bloka. Noći od 1. do 4. jula su zauzete, 5. juli je slobodan za dolazak. Početak mora biti danas ili kasnije po lokalnom vremenu Sarajeva. Preklapanje vraća 409. DELETE /calendar/{id} uklanja vlasnikov blok. GET /listings/{id}/calendar javno vraća id, check_in i check_out za tekuće i buduće blokove. Kalendar se vodi ručno bez naplate i automatskog prihvatanja rezervacija.

GET /listings?check_in=2030-07-01&check_out=2030-07-05 vraća slobodne dnevne oglase. Za mapu pošalji sva četiri ruba prikaza, npr. `GET /listings?south=43.8&west=18.2&north=43.9&east=18.5`. Kombinuj s postojećim filterima i paginacijom. Pri kreiranju i zamjeni oglasa opcionalno pošalji oba broja lat i lon u decimalnim stepenima. Izostavljanje koordinata pri PUT briše tačku. Koordinate su javne, pa vlasniku ponudi približnu poziciju. Provjera obuhvata okvir BiH, bez provjere državne granice. Prikaz karte i markera implementira frontend.

## Agencije

Obični račun podnosi POST /agency sa `{"legal_name":"Primjer d.o.o.","registration":"1234567890123"}` (13 cifara JIB-a). GET /agency vraća vlastiti zahtjev. Administrator nakon ručne provjere firme i ovlaštenja za zastupanje bira zahtjev iz GET /admin/agencies i šalje PUT /admin/agencies/{account_id} sa `{"verified":true}` za odobrenje ili false za odbijanje ili opoziv. Odbijeni korisnik može ponoviti prijavu. Administratorsku ulogu is_admin dodjeljuje isključivo operater baze nakon provjere identiteta. Nema podrazumijevanog administratora. Nalog ne može odobriti samog sebe. GET /listings?verified_agency=true vraća oglase odobrenih agencija. Javni prikaz sadrži agency_name i verified_agency. Jedna agencija koristi jedan račun.

## Google prijava

U Google Cloud kreiraj OAuth Web client za tačan origin frontenda. Postavi GOOGLE_CLIENT_ID u lokalni .env i pokreni `docker compose up -d`. Frontend koristi Google Identity Services i šalje POST /google sa `{"credential":"<Google ID token>"}`. Odgovor je isti kao za /login. API provjerava potpis prema Google javnim ključevima, izdavaoca, primaoca, rok i potvrđeni e-mail. Ne šalji Google client secret. Ako je e-mail već registrovan lokalnom lozinkom, API vraća 409 bez automatskog povezivanja. Bez konfiguracije ili pri nedostupnosti ključeva vraća 503.

## Fotografije, monitoring i sigurnosne kopije

Razvojni Compose sprema slike na privatni volumen photos, izlaže [Prometheus](http://127.0.0.1:9090/alerts) samo lokalno i pokreće servis backup. Prva kopija nastaje pri pokretanju, zatim jednom dnevno. Pregledaj kopije sa `docker compose exec backup restic snapshots`. Lokalno Restic koristi razvojnu DB_PASSWORD. Sačuvaj lozinku. Brisanje volumena briše i lokalne kopije.

Produkcijski profil zahtijeva odvojene tajne. Pogledaj [operativni vodič](deploy/README.md) i [sigurnosni pregled](SECURITY.md). Za pokretanje na vlastitom serveru unaprijed postavi zasebno udaljeno odredište i obavještavanje dežurne ekipe.

## Provjera

tests/smoke.ps1 koristi PowerShell 7 i čistu testnu bazu. GitHub Actions pokreće ga automatski. Lokalno koristi zaseban privremeni Compose projekat u novom PowerShell prozoru. Zadnja komanda briše samo njegov testni volumen.

```powershell
$env:MONITOR_PORT='19090'
$env:MAIL_PORT='18026'
$env:API_PORT='18088'
$env:GOOGLE_CLIENT_ID=''
docker compose -p nadjistancheck up --build -d --wait
./tests/smoke.ps1
./tests/operations.ps1
docker compose -p nadjistancheck down -v
```
