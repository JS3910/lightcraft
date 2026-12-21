# What fork tickets name. Pure: ticket facts in, answers out.
# A ticket's facts: number, title, state, labels, text (its body and comments joined).

function Get-TicketHashes {
    # Every hex word of 7 to 40 characters in a ticket's text: the commits it names.
    param($Ticket)
    [regex]::Matches([string]$Ticket.text, '(?<![0-9a-zA-Z])[0-9a-f]{7,40}(?![0-9a-zA-Z])') |
        ForEach-Object { $_.Value }
}

function Find-TicketsNamingCommit {
    # The numbers of the tickets whose text names this commit by a prefix of its hash.
    param([string]$Hash, $Tickets)
    foreach ($t in $Tickets) {
        foreach ($h in (Get-TicketHashes $t)) {
            if ($Hash.StartsWith($h)) { $t.number; break }
        }
    }
}
