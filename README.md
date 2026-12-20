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
| GET /mine | Svi vlastiti oglasi, uključujući zatvorene. |
| POST /listings | Prijavljeni korisnik odmah objavljuje oglas. Vraća id. |
| PUT /listings/{id} | Vlasnik zamjenjuje sva polja iz primjera na aktivnom oglasu. |
| DELETE /listings/{id} | Vlasnik trajno zatvara oglas. Historija razgovora ostaje čitljiva. |
| POST /listings/{id}/photos | Vlasnik šalje jednu binarnu sliku kao tijelo zahtjeva, do 6 MiB, JPEG/PNG/WebP, do 4500 px po osi i 12 slika. Vraća id. |
| GET /photos/{id} | Javni JPEG za aktivan oglas, do 1800 px po osi. Prva slika je naslovna. |
| DELETE /photos/{id} | Samo vlasnik. |
| POST /listings/{id}/threads | Prijavljeni korisnik otvara razgovor s vlasnikom. Ponovni poziv vraća isti id. |
| GET /threads | Lični inbox s id, listing_id, buyer, owner_id, title, active, peer_name, last_message_id. |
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

## Provjera

tests/smoke.ps1 koristi PowerShell 7 i čistu testnu bazu. GitHub Actions pokreće ga automatski. Lokalno koristi zaseban privremeni Compose projekat u novom PowerShell prozoru. Zadnja komanda briše samo njegov testni volumen.

```powershell
$env:API_PORT='18088'
$env:GOOGLE_CLIENT_ID=''
docker compose -p nadjistancheck up --build -d --wait
./tests/smoke.ps1
docker compose -p nadjistancheck down -v
```

## Prije javne produkcije

- Uvesti HTTPS, ograničenja po IP adresi i nalogu, potvrdu e-maila, oporavak lozinke i čišćenje sesija.
- Odvojiti DB uloge migracija i aplikacije. Lokalni Compose koristi inicijalnog PostgreSQL korisnika. Uvesti upravljanje tajnama, backup i provjeru vraćanja.
- Dodati prijave zloupotreba, blokiranje korisnika, moderaciju, pravila čuvanja podataka i brisanje naloga. Obostrani chat potvrđuje kontakt, ne transakciju.
- Slike su u PostgreSQL-u. Prije većeg prometa planirati objektno skladište, kvote, paginaciju inboxa, nadzor i testove opterećenja.
- Provjeriti stvarni Google OAuth tok, proces provjere agencija i politiku otkazivanja prije uvođenja naplate i promocija.
