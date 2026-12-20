# Puštanje NađiStan API-ja u rad

Produkcijski Compose je zaseban projekat za jedan Linux server s Docker Compose v2. Koristi vlastiti PostgreSQL volumen. Postojeći razvojni podaci se ne prenose automatski. Planiraj prozor održavanja za nadogradnju i testiraj povrat iz backupa prije svake migracije. Migracija 004 poništava sesije nepotvrđenih lokalnih računa.

## Konfiguracija

DNS za API_DOMAIN treba voditi na server. Otvori TCP 80 i 443 prema Caddyju. API i PostgreSQL nemaju javne portove. Caddy zamjenjuje X-Real-IP adresom direktnog klijenta. Ako postoji dodatni proxy ili CDN, prvo konfiguriraj povjerenje samo za njegove adrese i provjeri stvarnu IP adresu na stagingu.

U korijenu izvan Gita kreiraj .env.production s dozvolama 0600 ili postavi vrijednosti iz upravitelja tajni. Pristup Docker daemonu ograniči na operatere. Varijable okruženja su vidljive korisnicima s Docker ovlastima.

| Varijabla | Vrijednost |
|---|---|
| DB_PASSWORD, API_DB_PASSWORD | Dvije različite nasumične heksadecimalne lozinke od 32 bajta, svaku generiši sa openssl rand -hex 32. |
| API_DOMAIN | DNS ime API-ja bez sheme i putanje. |
| FRONTEND_ORIGIN | Puna HTTPS adresa frontenda bez završne kose crte. |
| SMTP_HOST, SMTP_USER, SMTP_PASSWORD | SMTP servis sa obaveznim STARTTLS na portu 587. |
| MAIL_FROM | Potvrđena adresa pošiljaoca. Provjeri SPF, DKIM i DMARC kod provajdera. |
| GOOGLE_CLIENT_ID | OAuth web client s odobrenim originom. Prazna vrijednost isključuje Google prijavu. |

Na Linuxu iz korijena repozitorija koristi sljedeće komande.

```sh
dc() { docker compose --env-file .env.production -f compose.production.yaml "$@"; }
dc config -q
dc build api
dc up -d --wait
dc ps -a
dc logs --tail 40 migrate grants api proxy
```

Servisi migrate i grants trebaju završiti s kodom 0. Aplikacija koristi ograničenu ulogu nadji_api. Pri svakoj novoj tabeli provjeri dozvole u deploy/grants.sql. Za prvi administratorski račun operater kroz `dc exec db psql -U nadjistan -d nadjistan` provjerava identitet i adresu računa te postavlja is_admin samo za potvrđeni ID. Zabilježi ko je odobrio dodjelu. API nema rutu za dodjelu te uloge.

## Backup i povrat

Prije svake nadogradnje i po rasporedu na hostu pokreni sljedeće uz prethodno definisanu funkciju dc. Odaberi zaštićenu putanju izvan repozitorija. Dump uključuje lične podatke, slike, poruke i sesije.

```sh
set -eu
umask 077
backup="/var/backups/nadjistan-$(date -u +%Y%m%dT%H%M%SZ).dump"
dc exec -T db pg_dump -U nadjistan -Fc nadjistan > "$backup"
dc exec -T db pg_restore --list < "$backup" >/dev/null
```

Kopiju šifriraj i prenesi na odvojenu lokaciju po politici čuvanja. Provjera spiska ne zamjenjuje probno vraćanje. Za probu na izolovanom serveru s istom glavnom verzijom PostgreSQL-a koristi novu praznu bazu.

```sh
dc exec -T db createdb -U nadjistan restore_test
dc exec -T db pg_restore --exit-on-error --no-owner -U nadjistan -d restore_test < "$backup"
dc exec -T db psql -U nadjistan -d restore_test -c 'SELECT version,success FROM _sqlx_migrations'
```

Pri povratu zaustavi upise, vrati kopiju u zaseban volumen, provjeri migracije i broj zapisa, poništi sesije i izazove iz kopije, pokreni odgovarajuću verziju koda i grants. Preusmjeri promet tek nakon uspješne provjere. Nemoj vraćati staru verziju koda na nekompatibilnu shemu.

## Uslovi prije otvaranja za javnost

- Provjeri javni TLS, /health, CORS, WSS, stvarni dolazak potvrde i promjene lozinke, frontend stranice /verify i /reset, Google prijavu i odbijanje neispravnih tokena.
- Provjeri konkurentne zahtjeve na ciljnom hardveru. Po instanci postoje 3 mjesta za tešku obradu i 500 WebSocket veza. To su ograničenja, bez garancije kapaciteta. Kontroliši memoriju, CPU, broj veza, latencije, greške 429/5xx, veličinu baze i starost backupa. Uključi vanjski nadzor i upozorenja.
- Slanje e-maila koristi tri pokušaja iz memorije procesa. Restart može prekinuti isporuku. Nadzirati SMTP greške i koristiti ponovno slanje. Za garantovanu obradu uvesti trajni red. Fotografije su još u PostgreSQL-u. Odredi kvote i trošak skladištenja prije rasta prometa.
- Odredi rokove čuvanja, proces brisanja podataka, administratore i postupak za žalbe. Napravi sigurnosnu reviziju i provjeru zavisnosti prije izlaganja javnom internetu. Ograniči pristup računima administratora i zaštiti ih dodatnim faktorom preko kontrolisanog pristupnog sloja.
